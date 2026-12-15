using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Persistence;

internal interface IVerifiedFileRenameRecoveryService
{
    Task ReconcileAsync(CancellationToken cancellationToken = default);

    Task ReconcileAudiobookAsync(int audiobookId, CancellationToken cancellationToken = default);
}

internal sealed partial class VerifiedFileRenameRecoveryService(
    IDbContextFactory<ListenArrDbContext> dbContextFactory,
    IAudiobookFilePathIdentityResolver identityResolver,
    TimeProvider timeProvider,
    ILogger<VerifiedFileRenameRecoveryService> logger)
    : IVerifiedFileRenameRecoveryService
{
    internal Action<string>? AfterContentReadForTest { get; set; }
    private enum ContentProbeOutcome
    {
        Match,
        Missing,
        Unavailable,
        Mismatch
    }

    public Task ReconcileAsync(CancellationToken cancellationToken = default) =>
        ReconcileCoreAsync(audiobookId: null, cancellationToken);

    public Task ReconcileAudiobookAsync(int audiobookId, CancellationToken cancellationToken = default) =>
        ReconcileCoreAsync(audiobookId, cancellationToken);

    private async Task ReconcileCoreAsync(int? audiobookId, CancellationToken cancellationToken)
    {
        await using var readDb = await dbContextFactory.CreateDbContextAsync(
            cancellationToken);
        var operationIds = await readDb.VerifiedFileRenameJournals
            .AsNoTracking()
            .Where(journal =>
                journal.State != VerifiedFileRenameState.Completed
                && journal.State != VerifiedFileRenameState.CompletedSourceRetained
                && journal.State != VerifiedFileRenameState.RolledBack
                && (audiobookId == null || journal.AudiobookId == audiobookId))
            .OrderBy(journal => journal.CreatedAt)
            .ThenBy(journal => journal.OperationId)
            .Select(journal => journal.OperationId)
            .ToListAsync(cancellationToken);

        foreach (var operationId in operationIds)
        {
            cancellationToken.ThrowIfCancellationRequested();
            await ReconcileOperationAsync(operationId, cancellationToken);
        }
    }

    private async Task ReconcileOperationAsync(
        Guid operationId,
        CancellationToken cancellationToken)
    {
        await using var db = await dbContextFactory.CreateDbContextAsync(
            cancellationToken);
        var journal = await db.VerifiedFileRenameJournals
            .SingleOrDefaultAsync(
                candidate => candidate.OperationId == operationId,
                cancellationToken);
        if (journal == null || IsTerminal(journal.State))
        {
            return;
        }
        if (journal.ProtocolVersion != VerifiedFileRenameProtocol.Current)
        {
            MarkNeedsAttention(
                journal,
                "The interrupted verified organize journal uses an unsupported recovery protocol.");
            await db.SaveChangesAsync(cancellationToken);
            return;
        }

        var roots = await ResolveJournalRootsAsync(db, journal, cancellationToken);
        if (roots == null) return;
        var sourceProbe = await ProbeContentAsync(
            journal.SourcePath,
            roots.Value.Source,
            journal.SourceLength,
            journal.SourceSha256,
            cancellationToken);
        var targetProbe = await ProbeContentAsync(
            journal.DestinationPath,
            roots.Value.Destination,
            journal.SourceLength,
            journal.SourceSha256,
            cancellationToken);
        var stagingProbe = await ProbePathExistsAsync(
            journal.StagingPath,
            roots.Value.Destination,
            cancellationToken);
        var retirementProbe = await ProbePathExistsAsync(
            journal.RetirementPath,
            roots.Value.Source,
            cancellationToken);

        if (sourceProbe == ContentProbeOutcome.Unavailable
            || targetProbe == ContentProbeOutcome.Unavailable
            || stagingProbe == ContentProbeOutcome.Unavailable
            || retirementProbe == ContentProbeOutcome.Unavailable)
        {
            logger.LogWarning(
                "Verified organize recovery {OperationId} is waiting for storage availability",
                journal.OperationId);
            return;
        }

        if (!await ResolveByOwnerAsync(
                db, journal, roots.Value, sourceProbe, targetProbe, cancellationToken))
        {
            return;
        }

        journal.UpdatedAt = timeProvider.GetUtcNow().UtcDateTime;
        await db.SaveChangesAsync(cancellationToken);
        if (journal.State == VerifiedFileRenameState.CompletedSourceRetained)
        {
            logger.LogWarning(
                "Verified organize recovery {OperationId} completed with the old source retained: {Reason}",
                journal.OperationId,
                journal.Error);
        }
        else if (journal.State == VerifiedFileRenameState.NeedsAttention)
        {
            logger.LogWarning(
                "Verified organize recovery {OperationId} requires attention: {Reason}",
                journal.OperationId,
                journal.Error);
        }
    }

    private async Task<ContentProbeOutcome> ProbeContentAsync(
        string path,
        RootFolder? root,
        long expectedLength,
        string expectedSha256,
        CancellationToken cancellationToken)
    {
        try
        {
            var fullPath = Path.GetFullPath(path);
            var parentPath = Path.GetDirectoryName(fullPath);
            var fileName = Path.GetFileName(fullPath);
            if (string.IsNullOrWhiteSpace(parentPath)
                || string.IsNullOrWhiteSpace(fileName))
            {
                return ContentProbeOutcome.Mismatch;
            }

            using var parent = PinnedDirectoryCreation.OpenPinnedConfiguredHierarchy(
                root, parentPath,
                createMissing: false);
            var outcome = parent.TryOpenExistingFileWithOutcome(
                fileName,
                requireDeleteAccess: false,
                out var openedEntry);
            using var entry = openedEntry;
            if (outcome == PinnedFileOpenOutcome.NotFound) return ContentProbeOutcome.Missing;
            if (outcome == PinnedFileOpenOutcome.Unavailable) return ContentProbeOutcome.Unavailable;
            if (entry == null || !entry.IsRegularFile()) return ContentProbeOutcome.Mismatch;
            var visibility = ProbeReadVisibility(parent, entry);
            if (visibility != ContentProbeOutcome.Match) return visibility;
            var matches = await entry.MatchesAsync(expectedLength, expectedSha256, cancellationToken);
            AfterContentReadForTest?.Invoke(path);
            visibility = ProbeReadVisibility(parent, entry);
            return visibility != ContentProbeOutcome.Match ? visibility
                : matches ? ContentProbeOutcome.Match : ContentProbeOutcome.Mismatch;
        }
        catch (Exception exception) when (
            FileSystemSafety.IsProvenMissingPathException(exception))
        {
            return ContentProbeOutcome.Missing;
        }
        catch (Exception exception) when (exception is
            IOException or UnauthorizedAccessException
                or InvalidOperationException or NotSupportedException
                or PathTooLongException or System.Security.SecurityException
                or System.ComponentModel.Win32Exception)
        {
            return ContentProbeOutcome.Unavailable;
        }
    }

    private static async Task<ContentProbeOutcome> ProbePathExistsAsync(
        string path,
        RootFolder? root,
        CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        try
        {
            var fullPath = Path.GetFullPath(path);
            var parentPath = Path.GetDirectoryName(fullPath);
            var fileName = Path.GetFileName(fullPath);
            if (string.IsNullOrWhiteSpace(parentPath)
                || string.IsNullOrWhiteSpace(fileName))
            {
                return ContentProbeOutcome.Mismatch;
            }

            using var parent = PinnedDirectoryCreation.OpenPinnedConfiguredHierarchy(
                root, parentPath,
                createMissing: false);
            var outcome = parent.TryOpenExistingFileWithOutcome(
                fileName,
                requireDeleteAccess: false,
                out var openedEntry);
            using var entry = openedEntry;
            return outcome switch
            {
                PinnedFileOpenOutcome.NotFound => ContentProbeOutcome.Missing,
                PinnedFileOpenOutcome.Unavailable => ContentProbeOutcome.Unavailable,
                _ => ContentProbeOutcome.Match
            };
        }
        catch (Exception exception) when (
            FileSystemSafety.IsProvenMissingPathException(exception))
        {
            return ContentProbeOutcome.Missing;
        }
        catch (Exception exception) when (exception is
            IOException or UnauthorizedAccessException
                or InvalidOperationException or NotSupportedException
                or PathTooLongException or System.Security.SecurityException
                or System.ComponentModel.Win32Exception)
        {
            return ContentProbeOutcome.Unavailable;
        }
    }

    private static bool IsTerminal(VerifiedFileRenameState state) =>
        state is VerifiedFileRenameState.Completed
            or VerifiedFileRenameState.CompletedSourceRetained
            or VerifiedFileRenameState.RolledBack;

    private static void MarkNeedsAttention(
        VerifiedFileRenameJournal journal,
        string reason)
    {
        journal.State = VerifiedFileRenameState.NeedsAttention;
        journal.Error = reason;
    }
}
