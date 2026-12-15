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

using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;
using Listenarr.Infrastructure.Persistence;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Downloads.Import
{
    /// <summary>
    /// Moves the hidden backups an upgrade leaves beside a book into the recycle bin, and removes
    /// them once they are older than the configured age.
    ///
    /// This runs after the replacement has committed and works from its history entry, so a failure
    /// here can never affect the new copy: the old one simply stays where it is until the next
    /// cycle. Everything goes in a "Listenarr" subfolder and only folders carrying this class's own
    /// marker are ever deleted, so a bin shared with other tools is safe.
    /// </summary>
    public sealed class ReplacedReleaseRecycler(
        IDbContextFactory<ListenArrDbContext> dbFactory,
        IUpgradeSettingsStore settingsStore,
        IAudiobookOperationCoordinator audiobookOperations,
        IFilesystemMutationCoordinator filesystemMutations,
        ILibraryFilesystemReadiness filesystemReadiness,
        ILogger<ReplacedReleaseRecycler> logger) : IReplacedReleaseRecycler
    {
        public const string BinFolderName = "Listenarr";
        public const string MarkerFileName = "replaced-copy.json";
        private const string UpgradeEvent = "ReleaseUpgraded";
        private const string RecycledProperty = "RecycledTo";
        private readonly HashSet<int> _reported = [];

        private sealed record OldFile(string Path, string Temporary);
        private sealed record UpgradeRecord(int Book, string Root, OldFile[] Old);
        private sealed record Marker(int AudiobookId, string? Title, DateTime RecycledAtUtc, MarkerFile[] Files);
        private sealed record MarkerFile(string OriginalPath, string StoredAs);

        public async Task RunCycleAsync(CancellationToken cancellationToken = default)
        {
            var settings = await settingsStore.GetAsync(cancellationToken);
            if (settings.RecycleBinPaths.Count == 0)
            {
                return;
            }

            await filesystemReadiness.WaitUntilReadyAsync(cancellationToken);
            await using var db = await dbFactory.CreateDbContextAsync(cancellationToken);
            var marker = $"\"{RecycledProperty}\"";
            var pending = await db.History
                .Where(entry => entry.EventType == UpgradeEvent && entry.Data != null && !entry.Data.Contains(marker))
                .OrderBy(entry => entry.Id)
                .ToListAsync(cancellationToken);
            foreach (var entry in pending)
            {
                try
                {
                    await RecycleAsync(db, entry, settings, cancellationToken);
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException or DbUpdateException)
                {
                    if (_reported.Add(entry.Id))
                    {
                        logger.LogWarning(ex, "Could not move the replaced copy of '{Title}' to the recycle bin; it stays beside the book and will be tried again", entry.AudiobookTitle);
                    }
                }
            }

            if (settings.RecycleBinCleanupDays > 0)
            {
                RemoveExpired(settings, DateTime.UtcNow.AddDays(-settings.RecycleBinCleanupDays), cancellationToken);
            }
        }

        private async Task RecycleAsync(ListenArrDbContext db, History entry, UpgradeSettings settings, CancellationToken ct)
        {
            var upgrade = JsonSerializer.Deserialize<UpgradeRecord>(entry.Data!);
            if (upgrade?.Old is not { Length: > 0 } || string.IsNullOrWhiteSpace(upgrade.Root))
            {
                return;
            }

            await filesystemMutations.ExecuteExclusiveAsync(
                outer => audiobookOperations.ExecuteExclusiveAsync(upgrade.Book, async inner =>
                {
                    var (destination, moved) = Move(entry, upgrade, settings);
                    if (destination == null)
                    {
                        return;
                    }

                    var data = JsonNode.Parse(entry.Data!)!.AsObject();
                    data[RecycledProperty] = moved > 0 ? destination : "missing";
                    entry.Data = data.ToJsonString();
                    entry.Message = moved > 0
                        ? $"Previous copy moved to {destination}"
                        : "Previous copy is no longer beside the book.";
                    await db.SaveChangesAsync(inner);
                }, outer),
                ct);
        }

        /// <summary>The folder used and how many files are in it, or a null folder to try again later.</summary>
        private (string? Destination, int Stored) Move(History entry, UpgradeRecord upgrade, UpgradeSettings settings)
        {
            var bin = ChooseBin(settings.RecycleBinPaths, upgrade.Root);
            if (bin == null)
            {
                if (_reported.Add(entry.Id))
                {
                    logger.LogWarning("No recycle bin folder can be reached for '{Title}'; its replaced copy stays beside the book", entry.AudiobookTitle);
                }
                return (null, 0);
            }

            var destination = Path.Combine(bin, BinFolderName, FolderName(entry));
            var planned = new List<(string Backup, string Target, MarkerFile Record)>();
            foreach (var old in upgrade.Old)
            {
                // These names come from a database row, so they are checked before any file is touched.
                var relative = Path.GetRelativePath(upgrade.Root, old.Path);
                if (Path.IsPathRooted(relative) || relative.StartsWith("..", StringComparison.Ordinal)
                    || Path.GetFileName(old.Temporary) != old.Temporary
                    || !old.Temporary.StartsWith(".listenarr-upgrade-", StringComparison.Ordinal)
                    || !old.Temporary.EndsWith(".bak", StringComparison.Ordinal))
                {
                    throw new IOException("The upgrade history names an unexpected file.");
                }

                planned.Add((
                    Path.Combine(Path.GetDirectoryName(old.Path)!, old.Temporary),
                    Path.Combine(destination, relative),
                    new MarkerFile(old.Path, relative)));
            }

            if (!planned.Any(file => File.Exists(file.Backup) || File.Exists(file.Target)))
            {
                // An unreachable drive looks the same as a missing file, so only believe the second
                // when the book's folder can be seen.
                return Directory.Exists(upgrade.Root) ? (destination, 0) : (null, 0);
            }

            Directory.CreateDirectory(destination);
            var markerPath = Path.Combine(destination, MarkerFileName);
            if (!File.Exists(markerPath))
            {
                File.WriteAllText(markerPath, JsonSerializer.Serialize(new Marker(
                    upgrade.Book, entry.AudiobookTitle, DateTime.UtcNow, [.. planned.Select(file => file.Record)])));
            }

            foreach (var (backup, target, _) in planned)
            {
                if (File.Exists(backup) && !File.Exists(target))
                {
                    Directory.CreateDirectory(Path.GetDirectoryName(target)!);
                    File.Move(backup, target);
                }
            }

            logger.LogInformation("Moved the replaced copy of '{Title}' to {Destination}", entry.AudiobookTitle, destination);
            return (destination, planned.Count);
        }

        private static string? ChooseBin(IReadOnlyList<string> bins, string root)
        {
            var reachable = bins.Where(Directory.Exists).ToList();
            return reachable.FirstOrDefault(bin => string.Equals(
                    Path.GetPathRoot(bin), Path.GetPathRoot(root), StringComparison.OrdinalIgnoreCase))
                ?? reachable.FirstOrDefault();
        }

        private static string FolderName(History entry)
        {
            var invalid = Path.GetInvalidFileNameChars().Concat(['<', '>', ':', '"', '/', '\\', '|', '?', '*']).ToHashSet();
            var title = string.Concat((entry.AudiobookTitle ?? "Unknown").Where(c => !invalid.Contains(c) && !char.IsControl(c)));
            title = title.Length > 80 ? title[..80] : title;
            return string.Create(CultureInfo.InvariantCulture, $"{entry.Timestamp:yyyy-MM-dd HHmm} {title.Trim(' ', '.')} ({entry.Id})");
        }

        private void RemoveExpired(UpgradeSettings settings, DateTime cutoffUtc, CancellationToken ct)
        {
            foreach (var bin in settings.RecycleBinPaths)
            {
                var folder = new DirectoryInfo(Path.Combine(bin, BinFolderName));
                if (!folder.Exists || folder.LinkTarget != null)
                {
                    continue;
                }

                foreach (var stored in folder.EnumerateDirectories())
                {
                    ct.ThrowIfCancellationRequested();
                    try
                    {
                        var markerPath = Path.Combine(stored.FullName, MarkerFileName);
                        if (stored.LinkTarget != null || !File.Exists(markerPath))
                        {
                            continue;
                        }

                        var marker = JsonSerializer.Deserialize<Marker>(File.ReadAllText(markerPath));
                        if (marker == null || marker.RecycledAtUtc == default || marker.RecycledAtUtc > cutoffUtc)
                        {
                            continue;
                        }

                        stored.Delete(recursive: true);
                        logger.LogInformation("Deleted the replaced copy in {Folder} after its keep period", stored.FullName);
                    }
                    catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException)
                    {
                        logger.LogWarning(ex, "Could not clean up {Folder} in the recycle bin", stored.FullName);
                    }
                }
            }
        }
    }

    public sealed class ReplacedReleaseRecyclerService(
        IReplacedReleaseRecycler recycler,
        IWorkerCycleRunner cycleRunner) : BackgroundService
    {
        protected override Task ExecuteAsync(CancellationToken stoppingToken) => cycleRunner.RunPeriodicAsync(
            nameof(ReplacedReleaseRecyclerService),
            TimeSpan.FromMinutes(1),
            () => TimeSpan.FromMinutes(2),
            recycler.RunCycleAsync,
            stoppingToken);
    }
}
