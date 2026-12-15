using Listenarr.Infrastructure.Configuration.Upgrades;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Downloads.Cleanup;

public partial class MovedDownloadCleanupProcessor
{
    private static async Task<bool> CanReleaseClientOwnedSourceAsync(
        IDownloadClientGateway gateway,
        DownloadClientConfiguration client,
        Download download,
        CancellationToken cancellationToken)
    {
        // Stored completion/removability and age-based fallbacks cannot release
        // payloads retained for the download client's ownership.
        var liveItem = await gateway.GetQueueItemAsync(client, download, new QueueItem
        {
            Id = download.GetExternalId() ?? download.Id,
            DownloadClientId = client.Id
        }, cancellationToken);
        return liveItem.CanMoveFiles == true;
    }

    /// <summary>
    /// Delete what a finished Usenet job left in the download folder. The client only deletes the files of
    /// failed jobs, so "remove and delete" would otherwise keep a second copy of every imported book.
    /// </summary>
    private async Task DeleteUsenetSourceAsync(
        IServiceProvider services,
        DownloadClientConfiguration client,
        Download download,
        CancellationToken cancellationToken)
    {
        var path = download.GetMetadataString("ClientContentPath");
        if (!(string.Equals(client.Type, "sabnzbd", StringComparison.OrdinalIgnoreCase)
                || string.Equals(client.Type, "nzbget", StringComparison.OrdinalIgnoreCase))
            || string.IsNullOrWhiteSpace(path)
            || !(File.Exists(path) || Directory.Exists(path)))
        {
            return;
        }

        try
        {
            var libraries = await services.GetRequiredService<IRootFolderRepository>().GetAllAsync();
            var others = (await services.GetRequiredService<IDownloadRepository>().GetAllAsync())
                .Where(other => other.Id != download.Id)
                .Select(other => other.GetMetadataString("ClientContentPath"));
            var book = await services.GetRequiredService<IAudiobookFileRepository>()
                .GetByAudiobookIdAsync(download.AudiobookId ?? 0, cancellationToken);
            var reason = UsenetSourceGuard.ReasonToKeep(
                path, libraries.Select(library => library.Path), others, book.Select(file => file.Path));
            if (reason != null)
            {
                logger.LogWarning("Kept {Path}: {Reason}", LogRedaction.SanitizeFilePath(path), reason);
                return;
            }

            if (Directory.Exists(path))
            {
                Directory.Delete(path, recursive: true);
            }
            else
            {
                File.Delete(path);
            }

            logger.LogInformation("Deleted the finished download in {Path}", LogRedaction.SanitizeFilePath(path));
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            logger.LogWarning(exception, "Could not delete the finished download in {Path}", LogRedaction.SanitizeFilePath(path));
        }
    }
}

/// <summary>Decides whether a finished download's folder can be deleted without touching anything else.</summary>
internal static class UsenetSourceGuard
{
    public static string? ReasonToKeep(
        string path,
        IEnumerable<string> libraries,
        IEnumerable<string?> otherDownloads,
        IEnumerable<string?> bookFiles)
    {
        var full = Path.TrimEndingDirectorySeparator(Path.GetFullPath(path));
        var parent = Path.GetDirectoryName(full);
        if (!Path.IsPathFullyQualified(path) || string.IsNullOrEmpty(parent) || Path.GetDirectoryName(parent) == null)
        {
            // A drive, a share, or a folder directly on one is never a single job.
            return "it is too close to the top of the drive to be one download";
        }

        if (new DirectoryInfo(full).LinkTarget != null)
        {
            return "it is a link to somewhere else";
        }

        if (libraries.Any(library => RecycleBinPaths.IsSameOrInside(full, library) || RecycleBinPaths.IsSameOrInside(library, full)))
        {
            return "it overlaps a library folder";
        }

        if (otherDownloads.Any(other => !string.IsNullOrWhiteSpace(other)
            && (RecycleBinPaths.IsSameOrInside(other, full) || RecycleBinPaths.IsSameOrInside(full, other))))
        {
            return "another download uses the same folder";
        }

        var files = bookFiles.Where(file => !string.IsNullOrWhiteSpace(file)).ToList();
        return files.Count == 0 || files.Any(file => !File.Exists(file) || RecycleBinPaths.IsSameOrInside(file!, full))
            ? "the imported book could not be found in the library"
            : null;
    }
}
