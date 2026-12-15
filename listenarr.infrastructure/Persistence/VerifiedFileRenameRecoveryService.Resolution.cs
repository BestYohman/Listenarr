using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Persistence;

internal sealed partial class VerifiedFileRenameRecoveryService
{
    /// <summary>
    /// Finishes an interrupted organize from where the library says the file is. The tracked file is never
    /// touched. A leftover is removed only when the tracked file, checked again beside it, holds the same
    /// content; any other file stays where it is. Returns false when the answer has to wait for storage.
    /// </summary>
    private async Task<bool> ResolveByOwnerAsync(
        ListenArrDbContext db,
        VerifiedFileRenameJournal journal,
        (RootFolder? Source, RootFolder? Destination) roots,
        ContentProbeOutcome sourceProbe,
        ContentProbeOutcome targetProbe,
        CancellationToken cancellationToken)
    {
        var ownerAtSource = await OwnerPointsToAsync(db, journal, journal.SourcePath, cancellationToken);
        var ownerAtDestination = await OwnerPointsToAsync(db, journal, journal.DestinationPath, cancellationToken);
        if (ownerAtSource is null || ownerAtDestination is null)
        {
            return false;
        }

        if (ownerAtSource == true && ownerAtDestination == true)
        {
            // Both names are one entry in the library, such as after a change of letter case only.
            // Nothing is removed, because the names may also be one file.
            journal.State = journal.State is VerifiedFileRenameState.OwnerMetadataReconciled
                    or VerifiedFileRenameState.SourceQuarantined
                    or VerifiedFileRenameState.SourceDeleted
                ? VerifiedFileRenameState.CompletedSourceRetained
                : VerifiedFileRenameState.RolledBack;
            journal.Error = "The organize finished after an interruption. Every file was retained.";
            return true;
        }

        if (ownerAtDestination == true)
        {
            if (targetProbe != ContentProbeOutcome.Match)
            {
                MarkNeedsAttention(
                    journal,
                    "The organized file is missing or was changed before the organize finished, so every remaining copy was kept.");
                return true;
            }

            var destination = (journal.DestinationPath, roots.Destination);
            await RemoveLeftoverAsync(journal, (journal.RetirementPath, roots.Source), destination, false, cancellationToken);
            await RemoveLeftoverAsync(journal, (journal.StagingPath, roots.Destination), destination, true, cancellationToken);
            journal.State = sourceProbe == ContentProbeOutcome.Missing
                ? VerifiedFileRenameState.Completed
                : VerifiedFileRenameState.CompletedSourceRetained;
            journal.Error = sourceProbe == ContentProbeOutcome.Missing
                ? null
                : "The organize finished after an interruption. The old file was retained.";
            return true;
        }

        if (ownerAtSource == true && sourceProbe != ContentProbeOutcome.Missing)
        {
            if (sourceProbe == ContentProbeOutcome.Match)
            {
                var source = (journal.SourcePath, roots.Source);
                await RemoveLeftoverAsync(journal, (journal.StagingPath, roots.Destination), source, true, cancellationToken);
                if (!await IsTrackedAsync(db, journal, journal.DestinationPath, cancellationToken))
                {
                    await RemoveLeftoverAsync(
                        journal, (journal.DestinationPath, roots.Destination), source, true, cancellationToken);
                }
            }

            journal.State = VerifiedFileRenameState.RolledBack;
            journal.Error = "The organize was interrupted before it finished. The file stays at its old place.";
            return true;
        }

        MarkNeedsAttention(
            journal,
            "The organize was interrupted and the library no longer points at either of its files, so every remaining copy was kept.");
        return true;
    }

    private async Task RemoveLeftoverAsync(
        VerifiedFileRenameJournal journal,
        (string Path, RootFolder? Root) leftover,
        (string Path, RootFolder? Root) tracked,
        bool mayBeUnfinished,
        CancellationToken cancellationToken)
    {
        try
        {
            using var trackedParent = PinnedDirectoryCreation.OpenPinnedConfiguredHierarchy(
                tracked.Root, Path.GetDirectoryName(tracked.Path)!, createMissing: false);
            using var trackedFile = trackedParent.TryOpenExistingFile(
                Path.GetFileName(tracked.Path), requireDeleteAccess: false);
            using var leftoverParent = PinnedDirectoryCreation.OpenPinnedConfiguredHierarchy(
                leftover.Root, Path.GetDirectoryName(leftover.Path)!, createMissing: false);
            using (var present = leftoverParent.TryOpenExistingFile(
                Path.GetFileName(leftover.Path), requireDeleteAccess: false))
            {
                if (present == null)
                {
                    return;
                }
            }

            using var leftoverFile = leftoverParent.OpenExistingFileForStableDelete(Path.GetFileName(leftover.Path));
            if (trackedFile != null
                && trackedFile.IsRegularFile()
                && leftoverFile.IsRegularFile()
                && !leftoverFile.MatchesObjectIdentity(trackedFile.GetObjectIdentity())
                && await trackedFile.MatchesAsync(journal.SourceLength, journal.SourceSha256, cancellationToken)
                && await IsRedundantAsync(journal, leftoverFile, trackedFile, mayBeUnfinished, cancellationToken)
                && trackedFile.VisiblePathMatches()
                && leftoverFile.VisiblePathMatches())
            {
                leftoverFile.Delete(immediateWindows: true);
                return;
            }
        }
        catch (Exception exception) when (
            FileSystemSafety.IsProvenMissingPathException(exception))
        {
            return;
        }
        catch (Exception exception) when (exception is
            IOException or UnauthorizedAccessException
                or InvalidOperationException or NotSupportedException
                or PathTooLongException or System.Security.SecurityException
                or System.ComponentModel.Win32Exception)
        {
            logger.LogWarning(exception, "Could not remove a leftover of organize {OperationId}", journal.OperationId);
        }

        logger.LogWarning(
            "Organize {OperationId} left {Path} in place",
            journal.OperationId,
            LogRedaction.SanitizeFilePath(leftover.Path));
    }

    private static async Task<bool> IsRedundantAsync(
        VerifiedFileRenameJournal journal,
        PinnedDirectoryCreation.PinnedFileEntry leftover,
        PinnedDirectoryCreation.PinnedFileEntry tracked,
        bool mayBeUnfinished,
        CancellationToken cancellationToken)
    {
        if (!mayBeUnfinished)
        {
            return await leftover.MatchesAsync(journal.SourceLength, journal.SourceSha256, cancellationToken);
        }

        await using var copy = leftover.OpenReadStream(bufferSize: 1024 * 1024, asynchronous: false);
        await using var source = tracked.OpenReadStream(bufferSize: 1024 * 1024, asynchronous: false);
        return await InterruptedCopy.HoldsNothingNewAsync(source, copy, cancellationToken);
    }

    private async Task<bool> IsTrackedAsync(
        ListenArrDbContext db,
        VerifiedFileRenameJournal journal,
        string path,
        CancellationToken cancellationToken)
    {
        var audiobook = await db.Audiobooks.AsNoTracking()
            .SingleAsync(candidate => candidate.Id == journal.AudiobookId, cancellationToken);
        var identity = await identityResolver.ResolveAsync(audiobook, path, cancellationToken);
        return string.IsNullOrWhiteSpace(identity.OwnershipKey)
            || await db.AudiobookFiles.AsNoTracking()
                .AnyAsync(file => file.PathOwnershipKey == identity.OwnershipKey, cancellationToken);
    }
}
