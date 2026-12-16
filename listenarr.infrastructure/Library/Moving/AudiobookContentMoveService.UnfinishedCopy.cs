using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Library.Moving;

internal sealed partial class AudiobookContentMoveService
{
    /// <summary>
    /// Whether an existing target is this move's own interrupted copy: an empty file, or one this move
    /// started in which every block is either the source's or was never filled in.
    /// </summary>
    private static async Task<bool> IsUnfinishedCopyAsync(
        MoveJobEntry entry,
        PinnedDirectoryCreation.PinnedFileEntry sourceEntry,
        PinnedDirectoryCreation.PinnedFileEntry targetEntry,
        CancellationToken cancellationToken)
    {
        await using var target = targetEntry.OpenReadStream(bufferSize: 1024 * 1024, asynchronous: false);
        if (target.Length == 0)
        {
            return true;
        }

        if (entry.CopyState == MoveJobEntryCopyState.Pending)
        {
            return false;
        }

        await using var source = sourceEntry.OpenReadStream(bufferSize: 1024 * 1024, asynchronous: false);
        return await InterruptedCopy.HoldsNothingNewAsync(source, target, cancellationToken);
    }

    /// <summary>
    /// Refuses a move before anything is written when the destination holds other files, or a different file
    /// under the name of one of the book's. Found later, it would leave the book half moved.
    /// </summary>
    private async Task EnsureTargetCanTakeBookAsync(
        AudiobookContentMoveRequest request,
        string source,
        string target,
        IReadOnlyCollection<MoveJobEntry> manifest,
        CancellationToken cancellationToken)
    {
        if (await GetJobPhaseAsync(request.JobId, cancellationToken) >= MoveJobPhase.Copying)
        {
            return;
        }

        try
        {
            ValidateExistingDestinationContents(
                request, source, target, manifest, request.TargetSemantics, request.TargetDirectoryOwnership);
        }
        catch (MoveNeedsAttentionException exception)
        {
            logger.LogWarning(exception, "Move {JobId} was refused because of its destination", request.JobId);
            throw new MoveTargetOccupiedException(MoveJobPublicProjection.TargetNotEmpty);
        }

        foreach (var entry in manifest.Where(entry =>
            entry.EntryType == MoveJobEntryType.File
            && IsPhysicalManifestEntry(entry)
            && entry.CopyState == MoveJobEntryCopyState.Pending))
        {
            cancellationToken.ThrowIfCancellationRequested();
            var targetPath = ResolveManifestPath(target, entry, request.TargetSemantics, "target");
            if (!TryGetMarkerlessPathAttributes(targetPath, out var attributes))
            {
                continue;
            }

            if ((attributes & (FileAttributes.Directory | FileAttributes.ReparsePoint)) != 0
                || !await HasSameContentOrIsEmptyAsync(
                    ResolveManifestPath(source, entry, request.SourceSemantics, "source"),
                    targetPath,
                    cancellationToken))
            {
                logger.LogWarning(
                    "Move {JobId} was refused because a different file already exists at {File}",
                    request.JobId,
                    LogRedaction.SanitizeFilePath(targetPath));
                throw new MoveTargetOccupiedException(MoveJobPublicProjection.TargetOccupied);
            }
        }
    }

    private static async Task<bool> HasSameContentOrIsEmptyAsync(
        string sourcePath,
        string targetPath,
        CancellationToken cancellationToken)
    {
        await using var target = OpenSharedRead(targetPath);
        if (target.Length == 0)
        {
            return true;
        }

        await using var source = OpenSharedRead(sourcePath);
        if (source.Length != target.Length)
        {
            return false;
        }

        var targetBuffer = new byte[1024 * 1024];
        var sourceBuffer = new byte[1024 * 1024];
        while (true)
        {
            var read = await target.ReadAtLeastAsync(
                targetBuffer, targetBuffer.Length, throwOnEndOfStream: false, cancellationToken);
            var expected = await source.ReadAtLeastAsync(
                sourceBuffer, sourceBuffer.Length, throwOnEndOfStream: false, cancellationToken);
            if (read != expected
                || !targetBuffer.AsSpan(0, read).SequenceEqual(sourceBuffer.AsSpan(0, read)))
            {
                return false;
            }

            if (read == 0)
            {
                return true;
            }
        }

        static FileStream OpenSharedRead(string path) =>
            new(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete, bufferSize: 1);
    }
}
