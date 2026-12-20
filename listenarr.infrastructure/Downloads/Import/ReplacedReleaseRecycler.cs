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
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Nodes;
using Listenarr.Infrastructure.Configuration.Upgrades;
using Listenarr.Infrastructure.Persistence;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.DependencyInjection;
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
    public sealed partial class ReplacedReleaseRecycler(
        IDbContextFactory<ListenArrDbContext> dbFactory,
        IUpgradeSettingsStore settingsStore,
        IAudiobookOperationCoordinator audiobookOperations,
        IFilesystemMutationCoordinator filesystemMutations,
        ILibraryFilesystemReadiness filesystemReadiness,
        ILogger<ReplacedReleaseRecycler> logger,
        IMoveQueueService? moves = null) : IReplacedReleaseRecycler
    {
        public const string BinFolderName = RecycleBinPaths.FolderName;
        public const string MarkerFileName = "replaced-copy.json";
        private const string UpgradeEvent = "ReleaseUpgraded";
        private const string RecycledProperty = "RecycledTo";
        private readonly HashSet<int> _reported = [];
        private readonly HashSet<string> _refused = new(StringComparer.OrdinalIgnoreCase);

        private const string DestinationProperty = "RecyclingTo";
        private const string UpgradePrefix = ".listenarr-upgrade-";

        private sealed record OldFile(string Path, string Temporary, long Length = 0, string? Digest = null);
        private sealed record UpgradeRecord(int Book, string Root, OldFile[] Old);
        private sealed record Marker(int AudiobookId, string? Title, DateTime RecycledAtUtc, MarkerFile[] Files);
        private sealed record MarkerFile(string OriginalPath, string StoredAs);
        private sealed record PlannedFile(string? Backup, string Target, OldFile File, MarkerFile Record);

        public async Task RunCycleAsync(CancellationToken cancellationToken = default)
        {
            var settings = await settingsStore.GetAsync(cancellationToken);
            if (settings.RecycleBinPaths.Count == 0)
            {
                return;
            }

            await filesystemReadiness.WaitUntilReadyAsync(cancellationToken);
            await using var db = await dbFactory.CreateDbContextAsync(cancellationToken);

            // Checked every time and not only when the setting is saved: a library folder can be added
            // over a bin later, and from then on nothing here may move or delete.
            var libraries = await db.RootFolders.AsNoTracking().Select(root => root.Path).ToListAsync(cancellationToken);
            var bins = settings.RecycleBinPaths
                .Where(bin => !libraries.Any(library => RecycleBinPaths.Overlap(bin, library)))
                .ToList();
            foreach (var bin in settings.RecycleBinPaths.Except(bins).Where(bin => _refused.Add(bin)))
            {
                logger.LogWarning("Recycle bin folder {Bin} overlaps a library folder, so it is not used", LogRedaction.SanitizeFilePath(bin));
            }

            var marker = $"\"{RecycledProperty}\"";
            var pending = await db.History
                .Where(entry => entry.EventType == UpgradeEvent && entry.Data != null && !entry.Data.Contains(marker))
                .OrderBy(entry => entry.Id)
                .ToListAsync(cancellationToken);
            foreach (var entry in pending)
            {
                try
                {
                    await RecycleAsync(db, entry, bins, cancellationToken);
                }
                catch (Exception ex) when (ex is not (OperationCanceledException or OutOfMemoryException or StackOverflowException))
                {
                    // One book's trouble must not hold up the rest or the cleanup below.
                    if (_reported.Add(entry.Id))
                    {
                        logger.LogWarning(ex, "Could not move the replaced copy of '{Title}' to the recycle bin; it stays beside the book and will be tried again", entry.AudiobookTitle);
                    }
                }
            }

            if (settings.RecycleBinCleanupDays > 0)
            {
                await RemoveExpiredAsync(db, bins, DateTime.UtcNow.AddDays(-settings.RecycleBinCleanupDays), cancellationToken);
            }
        }

        private async Task RecycleAsync(ListenArrDbContext db, History entry, IReadOnlyList<string> bins, CancellationToken ct)
        {
            var upgrade = JsonSerializer.Deserialize<UpgradeRecord>(entry.Data!);
            if (upgrade?.Old is not { Length: > 0 } || string.IsNullOrWhiteSpace(upgrade.Root))
            {
                return;
            }

            await filesystemMutations.ExecuteExclusiveAsync(
                outer => audiobookOperations.ExecuteExclusiveAsync(upgrade.Book, async inner =>
                {
                    if (moves != null)
                    {
                        // A queued move has listed this book's files; taking one away would make it fail.
                        await moves.EnsureFilesystemMutationAllowedAsync(upgrade.Book, inner);
                    }

                    await StoreAsync(db, entry, upgrade, bins, inner);
                }, outer),
                ct);
        }

        private async Task StoreAsync(
            ListenArrDbContext db,
            History entry,
            UpgradeRecord upgrade,
            IReadOnlyList<string> bins,
            CancellationToken ct)
        {
            var book = await db.Audiobooks.AsNoTracking()
                .Where(candidate => candidate.Id == upgrade.Book)
                .Select(candidate => new { candidate.BasePath })
                .SingleOrDefaultAsync(ct);
            var data = JsonNode.Parse(entry.Data!)!.AsObject();
            var destination = data[DestinationProperty]?.GetValue<string>();
            var started = destination != null;
            if (destination == null || !bins.Any(bin => RecycleBinPaths.IsSameOrInside(destination, Path.Combine(bin, BinFolderName))))
            {
                var bin = ChooseBin(bins, upgrade.Root);
                if (bin == null)
                {
                    if (_reported.Add(entry.Id))
                    {
                        logger.LogWarning("No recycle bin folder can be reached for '{Title}'; its replaced copy stays beside the book", entry.AudiobookTitle);
                    }
                    return;
                }

                destination = Path.Combine(bin, BinFolderName, FolderName(entry));
            }

            var planned = upgrade.Old.Select(old => Plan(old, upgrade.Root, book?.BasePath, destination)).ToList();
            if (!planned.Any(file => file.Backup != null || File.Exists(file.Target)))
            {
                // An unplugged drive looks the same as a missing file, so only believe the second when
                // the book's folder can be seen, or when the book is gone and the folder above can.
                var parent = Path.GetDirectoryName(Path.TrimEndingDirectorySeparator(upgrade.Root));
                var moved = book?.BasePath;
                if (started && !Directory.Exists(destination))
                {
                    // It may have arrived there before the app stopped, on a drive that is now unplugged.
                    return;
                }

                if (Directory.Exists(upgrade.Root) && (string.IsNullOrWhiteSpace(moved) || Directory.Exists(moved))
                    || book == null && Directory.Exists(parent))
                {
                    data.Remove(DestinationProperty);
                    data[RecycledProperty] = "missing";
                    entry.Data = data.ToJsonString();
                    entry.Message = "Previous copy is no longer beside the book.";
                    await db.SaveChangesAsync(ct);
                }
                return;
            }

            // Written down first, so a second attempt continues in the same place.
            data[DestinationProperty] = destination;
            entry.Data = data.ToJsonString();
            await db.SaveChangesAsync(ct);

            Directory.CreateDirectory(destination);
            var markerPath = Path.Combine(destination, MarkerFileName);
            async Task WriteMarkerAsync()
            {
                var partial = markerPath + ".partial";
                await File.WriteAllTextAsync(partial, JsonSerializer.Serialize(new Marker(
                    upgrade.Book, entry.AudiobookTitle, DateTime.UtcNow, [.. planned.Select(file => file.Record)])), ct);
                File.Move(partial, markerPath, overwrite: true);
            }

            if (!File.Exists(markerPath))
            {
                await WriteMarkerAsync();
            }

            foreach (var file in planned.Where(file => file.Backup != null))
            {
                Directory.CreateDirectory(Path.GetDirectoryName(file.Target)!);
                await MoveFileAsync(file.Backup!, file.Target, file.File.Length, file.File.Digest,
                    string.Equals(Path.GetPathRoot(file.Backup), Path.GetPathRoot(file.Target), StringComparison.OrdinalIgnoreCase), ct);
            }

            // The keep period starts now, however long the files took to get here.
            await WriteMarkerAsync();
            var stored = planned.Count(file => File.Exists(file.Target));
            data.Remove(DestinationProperty);
            data[RecycledProperty] = destination;
            entry.Data = data.ToJsonString();
            entry.Message = stored == planned.Count
                ? $"Previous copy moved to {destination}"
                : $"Previous copy moved to {destination}, but only {stored} of its {planned.Count} files were still there.";
            await db.SaveChangesAsync(ct);
            logger.LogInformation("Moved the replaced copy of '{Title}' to {Destination}", entry.AudiobookTitle, destination);
        }

        private static PlannedFile Plan(OldFile old, string root, string? currentRoot, string destination)
        {
            // These names come from a database row, so they are checked before any file is touched.
            var relative = Path.GetRelativePath(root, old.Path);
            // "...And Ladies of the Club" is a name inside the folder; only a ".." step leaves it.
            if (Path.IsPathRooted(relative) || (relative == ".." || relative.StartsWith(".." + Path.DirectorySeparatorChar, StringComparison.Ordinal) || relative.StartsWith(".." + Path.AltDirectorySeparatorChar, StringComparison.Ordinal))
                || Path.GetFileName(old.Temporary) != old.Temporary
                || !old.Temporary.StartsWith(UpgradePrefix, StringComparison.Ordinal)
                || !old.Temporary.EndsWith(".bak", StringComparison.Ordinal))
            {
                throw new IOException("The upgrade history names an unexpected file.");
            }

            var folder = Path.GetDirectoryName(relative) ?? string.Empty;
            // The book may have been moved or renamed since, taking the hidden copy along.
            var backup = new[] { root, currentRoot }
                .Where(candidate => !string.IsNullOrWhiteSpace(candidate))
                .Select(candidate => Path.Combine(candidate!, folder, old.Temporary))
                .FirstOrDefault(File.Exists);
            return new PlannedFile(backup, Path.Combine(destination, relative), old, new MarkerFile(old.Path, relative));
        }

        /// <summary>
        /// Move one file into the bin. Within a drive that is a rename. Between drives it is a copy, which
        /// can be cut off, so the original goes only once the copy has been read back and matches.
        /// </summary>
        internal static async Task MoveFileAsync(
            string backup,
            string target,
            long length,
            string? digest,
            bool sameDrive,
            CancellationToken ct)
        {
            if (File.Exists(target))
            {
                // Left by an attempt that was cut off before it removed the original.
                if (await MatchesAsync(target, length, digest, ct))
                {
                    File.Delete(backup);
                    return;
                }

                File.Delete(target);
            }

            if (sameDrive)
            {
                File.Move(backup, target);
                return;
            }

            if (FreeSpace(target) is { } free && free < length)
            {
                throw new IOException("There is not enough free space for it in the recycle bin.");
            }

            var partial = target + ".partial";
            try
            {
                await using (var read = new FileStream(backup, FileMode.Open, FileAccess.Read, FileShare.Read, 131072, useAsync: true))
                await using (var write = new FileStream(partial, FileMode.Create, FileAccess.Write, FileShare.None, 131072, useAsync: true))
                {
                    await read.CopyToAsync(write, ct);
                    write.Flush(flushToDisk: true);
                }

                if (!await MatchesAsync(partial, length, digest, ct))
                {
                    throw new IOException("The copy in the recycle bin did not match the original, so the original was kept.");
                }
            }
            catch
            {
                // A half copy would otherwise keep a full drive full.
                File.Delete(partial);
                throw;
            }

            File.Move(partial, target);
            File.Delete(backup);
        }

        private static long? FreeSpace(string path)
        {
            try
            {
                return Path.GetPathRoot(path) is { Length: > 0 } root ? new DriveInfo(root).AvailableFreeSpace : null;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException)
            {
                // A network share without a drive letter does not say.
                return null;
            }
        }

        private static async Task<bool> MatchesAsync(string path, long length, string? digest, CancellationToken ct)
        {
            await using var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read, 131072, useAsync: true);
            return file.Length == length
                && string.Equals(Convert.ToHexString(await SHA256.HashDataAsync(file, ct)), digest, StringComparison.OrdinalIgnoreCase);
        }

        private static string? ChooseBin(IReadOnlyList<string> bins, string root)
        {
            // One on the book's own drive needs no copying. A listed folder that was deleted is passed over.
            return bins.FirstOrDefault(bin => Directory.Exists(bin) && string.Equals(
                    Path.GetPathRoot(bin), Path.GetPathRoot(root), StringComparison.OrdinalIgnoreCase))
                ?? bins.FirstOrDefault(Directory.Exists);
        }

        private static string FolderName(History entry)
        {
            var invalid = Path.GetInvalidFileNameChars().Concat(['<', '>', ':', '"', '/', '\\', '|', '?', '*']).ToHashSet();
            var title = string.Concat((entry.AudiobookTitle ?? "Unknown").Where(c => !invalid.Contains(c) && !char.IsControl(c)));
            title = title.Length > 80 ? title[..80] : title;
            return string.Create(CultureInfo.InvariantCulture, $"{entry.Timestamp:yyyy-MM-dd HHmm} {title.Trim(' ', '.')} ({entry.Id})");
        }
    }

    public sealed class ReplacedReleaseRecyclerService(
        IReplacedReleaseRecycler recycler,
        IServiceScopeFactory scopeFactory,
        IFilesystemMutationCoordinator filesystemMutations,
        ILibraryFilesystemReadiness filesystemReadiness,
        IWorkerCycleRunner cycleRunner) : BackgroundService
    {
        protected override Task ExecuteAsync(CancellationToken stoppingToken) => cycleRunner.RunPeriodicAsync(
            nameof(ReplacedReleaseRecyclerService),
            TimeSpan.FromMinutes(1),
            () => TimeSpan.FromMinutes(2),
            RunAsync,
            stoppingToken);

        private async Task RunAsync(CancellationToken cancellationToken)
        {
            await filesystemReadiness.WaitUntilReadyAsync(cancellationToken);
            using (var scope = scopeFactory.CreateScope())
            {
                // A swap runs under this same lock, so any record found here was left by one that was cut off.
                var imports = scope.ServiceProvider.GetRequiredService<IImportFinalizationService>();
                await filesystemMutations.ExecuteExclusiveAsync(imports.RecoverReplacementsAsync, cancellationToken);
            }

            await recycler.RunCycleAsync(cancellationToken);
        }
    }
}
