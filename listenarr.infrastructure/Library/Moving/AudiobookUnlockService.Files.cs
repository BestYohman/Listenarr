using Listenarr.Infrastructure.Persistence;
using Microsoft.EntityFrameworkCore;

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
            var bookIsAtTarget = files.Any(file => tracked.Contains(file.Target));
            if (!bookIsAtTarget && !files.Any(file => tracked.Contains(file.Source)))
            {
                // The library lists neither folder, so nobody can say which of these files are the book's.
                AddExisting(outcome.Check, files.SelectMany(file => new[] { file.Source, file.Target }));
                files = [];
            }

            foreach (var (entry, source, target) in files)
            {
                // A cover is not listed itself; it goes where the book is.
                var homeIsTarget = tracked.Contains(target) || bookIsAtTarget && !tracked.Contains(source);
                await SettleFileAsync(
                    homeIsTarget ? target : source,
                    [homeIsTarget ? source : target],
                    entry.Length,
                    entry.Sha256,
                    homeMayDiffer: false,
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
                    homeMayDiffer: false,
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
                    // Listenarr may have written new tags into it since.
                    homeMayDiffer: true,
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
            // A whole folder must match: "D:\Books" is not where "D:\Books2\..." lives.
            .Where(root => paths.Any(path => path.Equals(root, comparison)
                || path.StartsWith(root + Path.DirectorySeparatorChar, comparison)
                || Path.EndsInDirectorySeparator(root) && path.StartsWith(root, comparison)));
        return libraryFolders
            .Concat(paths.Select(path => Path.GetPathRoot(path)!))
            .FirstOrDefault(folder => !Directory.Exists(folder));
    }
}
