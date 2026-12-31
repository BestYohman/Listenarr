using System.Text.Json;
using Listenarr.Domain.Common;
using Listenarr.Infrastructure.Configuration.Upgrades;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Downloads.Cleanup;

public partial class MovedDownloadCleanupProcessor
{
    /// <summary>
    /// Whether the client may give up a torrent it kept seeding. Once the import is recorded and every file of the
    /// book is in the library, it goes straight away, as the owner asked, rather than seeding until the client
    /// stops it; otherwise only a torrent the client has stopped is released.
    /// </summary>
    private static async Task<bool> CanReleaseClientOwnedSourceAsync(
        IDownloadClientGateway gateway,
        DownloadClientConfiguration client,
        Download download,
        IServiceProvider services,
        ImportProof proof,
        CancellationToken cancellationToken)
    {
        if (await LibraryHoldsImportAsync(services, download, proof, cancellationToken))
        {
            return true;
        }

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
    /// Whether a recorded import put the book in the library and its files are all there, so the copy the
    /// download client kept is no longer needed.
    /// </summary>
    private static async Task<bool> LibraryHoldsImportAsync(
        IServiceProvider services,
        Download download,
        ImportProof proof,
        CancellationToken cancellationToken)
    {
        if (proof.Kind is not (ImportProofKind.CompletedProcessingJob or ImportProofKind.ImportedHistory)
            || download.AudiobookId is not int audiobookId)
        {
            return false;
        }

        var files = await services.GetRequiredService<IAudiobookFileRepository>()
            .GetByAudiobookIdAsync(audiobookId, cancellationToken);
        // Without knowing where the client keeps its copy, the book's files cannot be shown to lie outside it.
        var source = download.GetMetadataString("ClientContentPath");
        if (string.IsNullOrWhiteSpace(source))
        {
            source = download.DownloadPath;
        }

        return !string.IsNullOrWhiteSpace(source)
            && files.Count > 0
            && files.All(file => !string.IsNullOrWhiteSpace(file.Path)
                && File.Exists(file.Path)
                && !RecycleBinPaths.IsSameOrInside(file.Path, source));
    }

    /// <summary>
    /// Delete what a finished Usenet job left in the download folder. The client only deletes the files of
    /// failed jobs, so "remove and delete" would otherwise keep a second copy of every imported book.
    /// </summary>
    private async Task DeleteUsenetSourceAsync(
        IServiceProvider services,
        DownloadClientConfiguration client,
        Download download,
        ImportProof proof,
        CancellationToken cancellationToken)
    {
        // Only a recorded import shows which files are now in the library. An old record marked as moved does not.
        if (proof.Kind is not (ImportProofKind.CompletedProcessingJob or ImportProofKind.ImportedHistory))
        {
            return;
        }

        var path = download.GetMetadataString("ClientContentPath");
        if (!(string.Equals(client.Type, "sabnzbd", StringComparison.OrdinalIgnoreCase)
                || string.Equals(client.Type, "nzbget", StringComparison.OrdinalIgnoreCase))
            || string.IsNullOrWhiteSpace(path)
            || !(File.Exists(path) || Directory.Exists(path)))
        {
            return;
        }

        path = UsenetSourceGuard.JobFolderOf(path, download.Title) ?? path;
        try
        {
            var libraries = await services.GetRequiredService<IRootFolderRepository>().GetAllAsync();
            var others = (await services.GetRequiredService<IDownloadRepository>().GetAllAsync())
                .Where(other => other.Id != download.Id)
                .Select(other => other.GetMetadataString("ClientContentPath"));
            var book = await services.GetRequiredService<IAudiobookFileRepository>()
                .GetByAudiobookIdAsync(download.AudiobookId ?? 0, cancellationToken);
            var imported = (await services.GetRequiredService<IHistoryRepository>()
                    .GetByCorrelationIdAsync(proof.CorrelationId, cancellationToken))
                .Select(entry => UsenetSourceGuard.SourceOf(entry.Data))
                .OfType<string>();
            var reason = UsenetSourceGuard.ReasonToKeep(
                path, libraries.Select(library => library.Path), others, book.Select(file => file.Path))
                ?? UsenetSourceGuard.ReasonNotItsOwn(path, download.Title, [.. imported]);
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
    private const int DeepestBook = 5;

    // Left behind by unpacking and repairing, or sitting beside the audio in the release.
    private static readonly HashSet<string> Leftovers = new(StringComparer.OrdinalIgnoreCase)
    {
        ".par2", ".nzb", ".sfv", ".srr", ".srs", ".nfo", ".txt", ".url", ".log", ".md5", ".m3u", ".cue", ".opf",
        ".jpg", ".jpeg", ".png", ".webp", ".json", ".xml", ".html", ".db", ".ini"
    };

    /// <summary>Whether a file only came along with a release and is not worth keeping once the book is imported.</summary>
    public static bool IsLeftover(string path) => Leftovers.Contains(Path.GetExtension(path));

    /// <summary>
    /// A category can be set to have no folder per job, and a sorter can put several jobs in one. Such a
    /// folder is not named after the job, and deleting it would take other downloads along.
    /// </summary>
    public static bool IsNamedAfter(string? path, string? title)
    {
        // The job may have unpacked into a folder inside its own.
        var names = (path ?? string.Empty).Split(['/', '\\'], StringSplitOptions.RemoveEmptyEntries).TakeLast(2).ToList();
        var wanted = Letters(title);
        return names.Count > 0 && FileUtils.IsAudioFile(names[^1])
            || wanted.Length > 0 && names.Any(name => Letters(name).StartsWith(wanted, StringComparison.Ordinal))
            || JobFolderOf(path, title) != null;
    }

    /// <summary>
    /// The folder of the job itself, when what it unpacked lies deeper: a release can hold a folder for the series with
    /// one for the book inside. The client puts at most a number behind the name of the job.
    /// </summary>
    public static string? JobFolderOf(string? path, string? title)
    {
        var wanted = Letters(title);
        if (wanted.Length == 0 || string.IsNullOrWhiteSpace(path))
        {
            return null;
        }

        var folder = path.TrimEnd('/', '\\');
        for (var level = 0; level < DeepestBook && folder.Length > 0; level++)
        {
            // The client may run on another system, with the other kind of slash.
            var slash = folder.LastIndexOfAny(['/', '\\']);
            var name = Letters(folder[(slash + 1)..]);
            if (name.StartsWith(wanted, StringComparison.Ordinal) && name[wanted.Length..].All(char.IsAsciiDigit))
            {
                return folder;
            }

            folder = slash > 0 ? folder[..slash] : string.Empty;
        }

        return null;
    }

    public static string? ReasonNotItsOwn(string path, string? title, IReadOnlyCollection<string> importedFiles)
    {
        if (!IsNamedAfter(path, title))
        {
            return "its name does not match the download, so other downloads may share it";
        }

        var imported = importedFiles.ToHashSet(StringComparer.OrdinalIgnoreCase);
        var files = Directory.Exists(path) ? Directory.GetFiles(path, "*", SearchOption.AllDirectories) : [path];
        return files.Any(file => !imported.Contains(file) && !IsLeftover(file))
            ? "it holds files that were not imported"
            : null;
    }

    /// <summary>The downloaded file that an import history entry is about.</summary>
    public static string? SourceOf(string? data)
    {
        if (string.IsNullOrWhiteSpace(data))
        {
            return null;
        }

        try
        {
            using var document = JsonDocument.Parse(data);
            return document.RootElement.ValueKind == JsonValueKind.Object
                && document.RootElement.TryGetProperty("SourcePath", out var source)
                && source.ValueKind == JsonValueKind.String
                // A skipped file has no place in the library.
                && document.RootElement.TryGetProperty("FinalPath", out var final)
                && final.ValueKind == JsonValueKind.String && final.GetString() is { Length: > 0 }
                    ? source.GetString()
                    : null;
        }
        catch (JsonException)
        {
            return null;
        }
    }

    private static string Letters(string? text) =>
        string.Concat((text ?? string.Empty).Where(char.IsLetterOrDigit).Select(char.ToUpperInvariant));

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
