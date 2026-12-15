using Listenarr.Application.Common.Exceptions;
using Listenarr.Infrastructure.Persistence;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Library.Moving;

internal sealed partial class AudiobookUnlockService(
    IDbContextFactory<ListenArrDbContext> dbContextFactory,
    IMoveQueueService moveQueueService,
    IRootFolderRelocationService relocationService,
    IFileRegistrationRecoveryService registrationRecovery,
    IVerifiedFileRenameRecoveryService organizeRecovery,
    IFileRenameRecoveryReconciler renameRecovery,
    IFilesystemMutationCoordinator mutationCoordinator,
    IAudiobookOperationCoordinator audiobookCoordinator,
    TimeProvider timeProvider,
    ILogger<AudiobookUnlockService> logger) : IAudiobookUnlockService
{
    private const string ReleasedByUser = "Ended by the user. The files that were left stay where they are.";

    private static readonly StringComparer PathComparer = OperatingSystem.IsWindows()
        ? StringComparer.OrdinalIgnoreCase
        : StringComparer.Ordinal;

    public async Task<AudiobookLockState> GetStateAsync(
        int audiobookId,
        CancellationToken cancellationToken = default)
    {
        try
        {
            await moveQueueService.EnsureFilesystemMutationAllowedAsync(audiobookId, cancellationToken);
            return new AudiobookLockState(false, null, false);
        }
        catch (ApplicationConflictException exception)
        {
            return new AudiobookLockState(
                true,
                exception.SafeDetail,
                exception.Code is not ("move_already_active" or "root_folder_relocation_active"));
        }
    }

    public Task<AudiobookUnlockResult> UnlockAsync(
        int audiobookId,
        CancellationToken cancellationToken = default) =>
        mutationCoordinator.ExecuteExclusiveAsync(
            globalToken => audiobookCoordinator.ExecuteExclusiveAsync(
                audiobookId,
                token => UnlockCoreAsync(audiobookId, token),
                globalToken),
            cancellationToken);

    private async Task<AudiobookUnlockResult> UnlockCoreAsync(
        int audiobookId,
        CancellationToken cancellationToken)
    {
        var state = await GetStateAsync(audiobookId, cancellationToken);
        if (!state.Locked)
        {
            return new AudiobookUnlockResult(true, "This book is not locked.", []);
        }

        await using var db = await dbContextFactory.CreateDbContextAsync(cancellationToken);
        var stuckMoves = (await db.MoveJobs
                .AsSplitQuery()
                .Include(job => job.Entries)
                .Include(job => job.CreatedDirectories)
                .Where(job => job.AudiobookId == audiobookId
                    && job.Status != MoveJobStatus.Completed
                    && job.Status != MoveJobStatus.Superseded)
                .ToListAsync(cancellationToken))
            .Where(MoveRecoveryPolicy.BlocksFilesystemMutation)
            .ToList();
        if (await relocationService.IsAudiobookPathStateProtectedAsync(audiobookId, cancellationToken)
            || stuckMoves.Any(job => job.RelocationId.HasValue))
        {
            return new AudiobookUnlockResult(
                false,
                "This book is part of a library folder move that has not finished. Open Settings, Root Folders, and retry that move.",
                []);
        }

        if (stuckMoves.Any(job => job.Status.IsActive()
            && MoveExecutionProtocol.IsCurrent(job.ExecutionProtocolVersion)))
        {
            return new AudiobookUnlockResult(
                false, "A move of this book is still running or waiting to try again. Wait for it to finish.", []);
        }

        var offline = await FindOfflineFolderAsync(db, audiobookId, stuckMoves, cancellationToken);
        if (offline != null)
        {
            return new AudiobookUnlockResult(
                false, $"Listenarr cannot see {offline} right now. Connect that drive or folder and try again.", []);
        }

        // The ordinary recovery of each operation comes first: it finishes what can be finished.
        await registrationRecovery.ReconcileAudiobookAsync(audiobookId, cancellationToken);
        await organizeRecovery.ReconcileAudiobookAsync(audiobookId, cancellationToken);
        await renameRecovery.ReconcileAsync(cancellationToken);

        var tracked = await LoadTrackedPathsAsync(db, audiobookId, cancellationToken);
        var outcome = new UnlockOutcome();
        foreach (var job in stuckMoves)
        {
            await SettleMoveAsync(job, tracked, outcome, cancellationToken);
        }

        await SettleOrganizesAsync(db, audiobookId, tracked, outcome, cancellationToken);
        await SettleImportsAsync(db, audiobookId, tracked, outcome, cancellationToken);
        if (outcome.Failures.Count > 0)
        {
            return new AudiobookUnlockResult(
                false,
                "The book stays locked because a file could not be put back in its place. Close any program that uses it and try again.",
                outcome.Failures);
        }

        await SettleDeletionsAsync(db, audiobookId, cancellationToken);
        await db.SaveChangesAsync(CancellationToken.None);

        var after = await GetStateAsync(audiobookId, CancellationToken.None);
        logger.LogInformation(
            "Unlock of audiobook {AudiobookId}: locked={Locked}, files put back={Restored}, copies left={Left}",
            audiobookId,
            after.Locked,
            outcome.Restored,
            outcome.Left.Count);
        return new AudiobookUnlockResult(!after.Locked, Describe(after, outcome), outcome.Left);
    }

    private static string Describe(AudiobookLockState after, UnlockOutcome outcome)
    {
        if (after.Locked)
        {
            return after.Reason ?? "The book is still locked.";
        }

        var message = "The book is unlocked.";
        if (outcome.Restored > 0)
        {
            message += outcome.Restored == 1 ? " One file was put back." : $" {outcome.Restored} files were put back.";
        }

        if (outcome.Missing > 0)
        {
            message += outcome.Missing == 1
                ? " One file that the library lists is missing on disk; rescan the book."
                : $" {outcome.Missing} files that the library lists are missing on disk; rescan the book.";
        }

        if (outcome.Left.Count > 0)
        {
            message += outcome.Left.Count == 1
                ? " One extra copy stays on disk; you can delete it yourself."
                : $" {outcome.Left.Count} extra copies stay on disk; you can delete them yourself.";
        }

        return message;
    }

    private static async Task<HashSet<string>> LoadTrackedPathsAsync(
        ListenArrDbContext db,
        int audiobookId,
        CancellationToken cancellationToken)
    {
        var book = await db.Audiobooks.AsNoTracking()
            .Where(candidate => candidate.Id == audiobookId)
            .Select(candidate => new { candidate.BasePath, candidate.FilePath })
            .SingleOrDefaultAsync(cancellationToken);
        var paths = await db.AudiobookFiles.AsNoTracking()
            .Where(file => file.AudiobookId == audiobookId && file.Path != null)
            .Select(file => file.Path!)
            .ToListAsync(cancellationToken);
        if (paths.Count == 0 && !string.IsNullOrWhiteSpace(book?.FilePath))
        {
            paths.Add(book.FilePath);
        }

        return paths
            .Select(path => Path.IsPathFullyQualified(path) || string.IsNullOrWhiteSpace(book?.BasePath)
                ? path
                : Path.Join(book.BasePath, path))
            .Where(Path.IsPathFullyQualified)
            .Select(Path.GetFullPath)
            .ToHashSet(PathComparer);
    }

    private sealed class UnlockOutcome
    {
        public int Restored { get; set; }
        public int Missing { get; set; }
        public List<string> Left { get; } = [];
        public List<string> Failures { get; } = [];
    }
}
