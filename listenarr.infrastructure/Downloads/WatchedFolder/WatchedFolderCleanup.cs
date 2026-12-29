/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program. If not, see <https://www.gnu.org/licenses/>.
 */

using Listenarr.Domain.Common;
using Listenarr.Infrastructure.Configuration.Upgrades;
using Listenarr.Infrastructure.Downloads.Cleanup;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Downloads.WatchedFolder;

/// <summary>
/// Deletes downloads from the watched folder once their book is in the library. A folder goes only when every
/// audio file in it has a copy of the same size among the book's files, and nothing unknown is with them.
/// </summary>
internal sealed class WatchedFolderCleanup(IServiceProvider services, UpgradeSettings settings, ILogger logger)
{
    /// <summary>What Listenarr's own records call a download that came from here.</summary>
    internal const string Source = "Watched folder";

    private static readonly EnumerationOptions EveryFile = new()
    {
        RecurseSubdirectories = true,
        AttributesToSkip = 0
    };

    /// <summary>An imported download, and whether its folder is gone now.</summary>
    internal sealed record Imported(string Path, bool Deleted, WatchedFolderItem Item);

    public async Task<IReadOnlyList<Imported>> RunAsync(CancellationToken cancellationToken)
    {
        var downloads = (await services.GetRequiredService<IDownloadRepository>().GetAllAsync()).ToList();
        var imported = downloads
            .Where(download => download.Status == DownloadStatus.Moved
                && download.AudiobookId != null
                && download.GetMetadataString("Source") == Source
                && RecycleBinPaths.IsSameOrInside(download.DownloadPath, settings.WatchedFolder)
                && Directory.Exists(download.DownloadPath))
            .GroupBy(download => download.DownloadPath, StringComparer.Ordinal)
            .Select(group => group.MaxBy(download => download.StartedAt)!)
            .ToList();
        if (imported.Count == 0)
        {
            return [];
        }

        var inUse = downloads
            .Where(download => download.Status != DownloadStatus.Moved)
            .SelectMany(download => new[] { download.DownloadPath, download.GetMetadataString("ClientContentPath") })
            .ToList();
        var libraries = (await services.GetRequiredService<IRootFolderRepository>().GetAllAsync())
            .Select(root => root.Path)
            .ToList();
        var results = new List<Imported>();
        foreach (var download in imported)
        {
            cancellationToken.ThrowIfCancellationRequested();
            var (deleted, message) = settings.DeleteImportedFromWatchedFolder
                ? await DeleteAsync(download, libraries, inUse, cancellationToken)
                : (false, "Imported.");
            results.Add(new Imported(download.DownloadPath, deleted, new WatchedFolderItem(download.Title, message)));
        }

        return results;
    }

    private async Task<(bool Deleted, string Message)> DeleteAsync(
        Download download,
        IReadOnlyList<string> libraries,
        IReadOnlyList<string?> inUse,
        CancellationToken cancellationToken)
    {
        var folder = download.DownloadPath;
        try
        {
            var book = (await services.GetRequiredService<IAudiobookFileRepository>()
                    .GetByAudiobookIdAsync(download.AudiobookId!.Value, cancellationToken))
                .Select(file => file.Path)
                .ToList();
            var reason = RecycleBinPaths.IsSameOrInside(settings.WatchedFolder, folder)
                ? "it is the watched folder itself"
                : UsenetSourceGuard.ReasonToKeep(folder, libraries, inUse, book) ?? ReasonNotAllImported(folder, book);
            if (reason != null)
            {
                return (false, $"Imported. The download was kept, because {reason}.");
            }

            Directory.Delete(folder, recursive: true);
            DeleteEmptiedParents(folder);
            logger.LogInformation("Deleted '{Name}' from the watched folder, now that it is imported", download.Title);
            return (true, "Imported, and the download was deleted.");
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            logger.LogDebug(exception, "Could not delete {Path}", LogRedaction.SanitizeFilePath(folder));
            return (false, "Imported. The download could not be deleted yet, so Listenarr will try again.");
        }
    }

    private static string? ReasonNotAllImported(string folder, IEnumerable<string?> bookFiles)
    {
        var copies = bookFiles.Select(file => new FileInfo(file!).Length).ToList();
        foreach (var file in Directory.EnumerateFiles(folder, "*", EveryFile))
        {
            if (UsenetSourceGuard.IsLeftover(file))
            {
                continue;
            }

            if (!FileUtils.IsAudioFile(file))
            {
                return $"it also holds {Path.GetFileName(file)}";
            }

            // Each copy counts for one file only.
            if (!copies.Remove(new FileInfo(file).Length))
            {
                return $"{Path.GetFileName(file)} has no copy of the same size in the library";
            }
        }

        return null;
    }

    /// <summary>
    /// The folder around the book often has a scrambled name and nothing but the release's small files. It goes
    /// too, unless anything else is in there, such as another book or a download that is still unpacking.
    /// </summary>
    private void DeleteEmptiedParents(string folder)
    {
        for (var parent = Path.GetDirectoryName(folder);
            parent != null && !RecycleBinPaths.IsSameOrInside(settings.WatchedFolder, parent)
                && RecycleBinPaths.IsSameOrInside(parent, settings.WatchedFolder);
            parent = Path.GetDirectoryName(parent))
        {
            if (Directory.EnumerateDirectories(parent).Any()
                || !Directory.EnumerateFiles(parent, "*", EveryFile).All(UsenetSourceGuard.IsLeftover))
            {
                return;
            }

            Directory.Delete(parent, recursive: true);
        }
    }
}
