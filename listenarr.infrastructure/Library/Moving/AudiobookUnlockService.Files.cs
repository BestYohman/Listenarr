using System.Security.Cryptography;
using Listenarr.Infrastructure.Persistence;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Library.Moving;

internal sealed partial class AudiobookUnlockService
{
    private async Task SettleMoveAsync(
        MoveJob job,
        IReadOnlySet<string> tracked,
        UnlockOutcome outcome,
        CancellationToken cancellationToken)
    {
        if (!string.IsNullOrWhiteSpace(job.SourcePath) && !string.IsNullOrWhiteSpace(job.RequestedPath)
            && Path.IsPathFullyQualified(job.SourcePath) && Path.IsPathFullyQualified(job.RequestedPath))
        {
            var files = job.Entries
                .Where(entry => entry.EntryType == MoveJobEntryType.File
                    && !MoveManifestIdentity.IsBoundaryAuthorization(entry)
                    && !string.IsNullOrWhiteSpace(entry.RelativePath)
                    && !Path.IsPathRooted(entry.RelativePath))
                .Select(entry => (
                    Entry: entry,
                    Source: Path.GetFullPath(Path.Join(job.SourcePath, entry.RelativePath)),
                    Target: Path.GetFullPath(Path.Join(job.RequestedPath, entry.RelativePath))))
                .Where(file => !PathComparer.Equals(file.Source, file.Target))
                .ToList();
            // The library was pointed at the new folder in one step, so the book is wholly at one of them.
            var bookIsAtTarget = files.Any(file => tracked.Contains(file.Target));
            var bookIsKnown = bookIsAtTarget || files.Any(file => tracked.Contains(file.Source));
            foreach (var (entry, source, target) in bookIsKnown ? files : [])
            {
                await SettleFileAsync(
                    bookIsAtTarget ? target : source,
                    [bookIsAtTarget ? source : target],
                    entry.Length,
                    entry.Sha256,
                    outcome,
                    cancellationToken);
            }
        }

        job.Status = MoveJobStatus.Superseded;
        job.Error = ReleasedByUser;
        job.ActiveDeduplicationKey = null;
        job.LeaseOwner = null;
        job.LeaseExpiresAt = null;
        job.NextAttemptAt = null;
        job.UpdatedAt = timeProvider.GetUtcNow().UtcDateTime;
    }

    private async Task SettleOrganizesAsync(
        ListenArrDbContext db,
        int audiobookId,
        IReadOnlySet<string> tracked,
        UnlockOutcome outcome,
        CancellationToken cancellationToken)
    {
        var journals = await db.VerifiedFileRenameJournals
            .Where(journal => journal.AudiobookId == audiobookId
                && journal.State != VerifiedFileRenameState.Completed
                && journal.State != VerifiedFileRenameState.CompletedSourceRetained
                && journal.State != VerifiedFileRenameState.RolledBack)
            .ToListAsync(cancellationToken);
        foreach (var journal in journals)
        {
            var home = tracked.Contains(Path.GetFullPath(journal.DestinationPath))
                ? journal.DestinationPath
                : tracked.Contains(Path.GetFullPath(journal.SourcePath)) ? journal.SourcePath : null;
            if (home != null)
            {
                await SettleFileAsync(
                    home,
                    [journal.SourcePath, journal.DestinationPath, journal.RetirementPath, journal.StagingPath],
                    journal.SourceLength,
                    journal.SourceSha256,
                    outcome,
                    cancellationToken);
            }

            journal.State = VerifiedFileRenameState.RolledBack;
            journal.Error = ReleasedByUser;
            journal.UpdatedAt = timeProvider.GetUtcNow().UtcDateTime;
        }
    }

    private async Task SettleImportsAsync(
        ListenArrDbContext db,
        int audiobookId,
        IReadOnlySet<string> tracked,
        UnlockOutcome outcome,
        CancellationToken cancellationToken)
    {
        var journals = await db.FileMutationJournals
            .Where(journal => journal.AudiobookId == audiobookId
                && journal.State != FileMutationJournalState.Completed
                && journal.State != FileMutationJournalState.CompletedSourceRetained
                && journal.State != FileMutationJournalState.OwnerMetadataReconciled
                && journal.State != FileMutationJournalState.RolledBack)
            .ToListAsync(cancellationToken);
        foreach (var journal in journals)
        {
            var atDestination = tracked.Contains(Path.GetFullPath(journal.DestinationPath));
            if (atDestination || tracked.Contains(Path.GetFullPath(journal.SourcePath)))
            {
                await SettleFileAsync(
                    atDestination ? journal.DestinationPath : journal.SourcePath,
                    [atDestination ? journal.SourcePath : journal.DestinationPath],
                    journal.SourceLength,
                    journal.SourceSha256,
                    outcome,
                    cancellationToken);
            }

            // An import that reached the library is done, whatever became of its download.
            journal.State = atDestination && journal.AudiobookFileId == null
                ? FileMutationJournalState.CompletedSourceRetained
                : FileMutationJournalState.RolledBack;
            journal.Error = ReleasedByUser;
            journal.UpdatedAt = timeProvider.GetUtcNow().UtcDateTime;
        }
    }

    private async Task SettleDeletionsAsync(
        ListenArrDbContext db,
        int audiobookId,
        CancellationToken cancellationToken)
    {
        if (!await db.Audiobooks.AnyAsync(book => book.Id == audiobookId, cancellationToken))
        {
            return;
        }

        // The book is still in the library, so its deletion never finished and may be asked for again.
        db.AudiobookDeletionIntents.RemoveRange(await db.AudiobookDeletionIntents
            .Where(intent => intent.AudiobookId == audiobookId
                && (intent.State == AudiobookDeletionIntentState.Planned
                    || intent.State == AudiobookDeletionIntentState.NeedsAttention))
            .ToListAsync(cancellationToken));
    }

    /// <summary>
    /// A library folder that the interrupted operation used and that cannot be seen now. Without it nobody
    /// can tell which files are really gone.
    /// </summary>
    private static async Task<string?> FindOfflineFolderAsync(
        ListenArrDbContext db,
        int audiobookId,
        IEnumerable<MoveJob> moves,
        CancellationToken cancellationToken)
    {
        var organizes = await db.VerifiedFileRenameJournals.AsNoTracking()
            .Where(journal => journal.AudiobookId == audiobookId
                && journal.State != VerifiedFileRenameState.Completed
                && journal.State != VerifiedFileRenameState.CompletedSourceRetained
                && journal.State != VerifiedFileRenameState.RolledBack)
            .Select(journal => new { journal.SourcePath, journal.DestinationPath })
            .ToListAsync(cancellationToken);
        var paths = moves.SelectMany(job => new[] { job.SourcePath, job.RequestedPath })
            .Concat(organizes.SelectMany(journal => new[] { journal.SourcePath, journal.DestinationPath }))
            .Where(path => !string.IsNullOrWhiteSpace(path) && Path.IsPathFullyQualified(path))
            .Select(path => Path.GetFullPath(path!))
            .ToList();
        var comparison = OperatingSystem.IsWindows() ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal;
        var libraryFolders = (await db.RootFolders.AsNoTracking()
                .Select(root => root.Path)
                .ToListAsync(cancellationToken))
            .Where(Path.IsPathFullyQualified)
            .Select(root => Path.TrimEndingDirectorySeparator(Path.GetFullPath(root)))
            .Where(root => paths.Any(path => path.StartsWith(root, comparison)));
        return libraryFolders
            .Concat(paths.Select(path => Path.GetPathRoot(path)!))
            .FirstOrDefault(folder => !Directory.Exists(folder));
    }

    /// <summary>
    /// Makes sure the file the library lists is at <paramref name="home"/>, carrying it back from where the
    /// interrupted operation put it, and notes every other copy.
    /// </summary>
    private async Task SettleFileAsync(
        string home,
        IReadOnlyCollection<string> elsewhere,
        long length,
        string? sha256,
        UnlockOutcome outcome,
        CancellationToken cancellationToken)
    {
        var copies = elsewhere
            .Where(path => !PathComparer.Equals(Path.GetFullPath(path), Path.GetFullPath(home)) && File.Exists(path))
            .ToList();
        if (!File.Exists(home))
        {
            string? found = null;
            try
            {
                foreach (var copy in copies)
                {
                    if (await HasContentAsync(copy, length, sha256, cancellationToken))
                    {
                        found = copy;
                        break;
                    }
                }

                if (found != null)
                {
                    Directory.CreateDirectory(Path.GetDirectoryName(home)!);
                    File.Move(found, home, overwrite: false);
                    copies.Remove(found);
                    outcome.Restored++;
                }
                else
                {
                    outcome.Missing++;
                }
            }
            catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
            {
                logger.LogWarning(
                    exception,
                    "Could not put {File} back while unlocking its audiobook",
                    LogRedaction.SanitizeFilePath(home));
                outcome.Failures.Add(found ?? home);
                return;
            }
        }

        outcome.Left.AddRange(copies.Where(copy => !outcome.Left.Contains(copy, PathComparer)));
    }

    private static async Task<bool> HasContentAsync(
        string path,
        long length,
        string? sha256,
        CancellationToken cancellationToken)
    {
        await using var stream = new FileStream(
            path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete, bufferSize: 1024 * 1024);
        return stream.Length == length
            && (string.IsNullOrWhiteSpace(sha256)
                || string.Equals(
                    Convert.ToHexString(await SHA256.HashDataAsync(stream, cancellationToken)),
                    sha256,
                    StringComparison.OrdinalIgnoreCase));
    }
}
