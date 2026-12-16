using Listenarr.Infrastructure.Persistence;
using Microsoft.EntityFrameworkCore;

namespace Listenarr.Infrastructure.SystemDiagnostics.Updates;

/// <summary>
/// Work that a restart would cut off. Records older than a few hours are ignored: they are stuck, and a fix for
/// that may be in the very update they would hold up.
/// </summary>
public sealed class UpdateReadiness(IDbContextFactory<ListenArrDbContext> contexts)
{
    private static readonly TimeSpan Stuck = TimeSpan.FromHours(6);

    /// <summary>What Listenarr is busy with, for a message, or null when it can be restarted.</summary>
    public async Task<string?> FindWorkAsync(CancellationToken cancellationToken)
    {
        await using var db = await contexts.CreateDbContextAsync(cancellationToken);
        var recent = DateTime.UtcNow - Stuck;
        if (await db.MoveJobs.AnyAsync(
            job => (job.Status == MoveJobStatus.Running || job.Status == MoveJobStatus.Queued)
                && (job.UpdatedAt ?? job.EnqueuedAt) > recent,
            cancellationToken))
        {
            return "a book is being moved";
        }

        if (await db.DownloadProcessingJobs.AnyAsync(
            job => job.Status == ProcessingJobStatus.Processing && job.StartedAt > recent,
            cancellationToken))
        {
            return "a download is being imported";
        }

        // Listenarr fetches these itself. Those in a download client go on without it.
        return await db.Downloads.AnyAsync(
            download => download.DownloadClientId == DirectDownloadMetadataKeys.ClientId
                && download.Status == DownloadStatus.Downloading
                && download.StartedAt > recent,
            cancellationToken)
                ? "a file is being downloaded"
                : null;
    }
}
