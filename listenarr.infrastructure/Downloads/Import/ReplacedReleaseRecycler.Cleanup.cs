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
using Listenarr.Infrastructure.Configuration.Upgrades;
using Listenarr.Infrastructure.Persistence;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Downloads.Import
{
    public sealed partial class ReplacedReleaseRecycler
    {
        private async Task RemoveExpiredAsync(
            ListenArrDbContext db,
            IReadOnlyList<string> bins,
            DateTime cutoffUtc,
            CancellationToken ct)
        {
            var unfinished = (await db.History.AsNoTracking()
                    .Where(entry => entry.EventType == UpgradeEvent && entry.Data != null && entry.Data.Contains(DestinationProperty))
                    .Select(entry => entry.Id)
                    .ToListAsync(ct))
                .Select(id => string.Create(CultureInfo.InvariantCulture, $"({id})"))
                .ToList();
            foreach (var bin in bins)
            {
                try
                {
                    var folder = new DirectoryInfo(Path.Combine(bin, BinFolderName));
                    if (!folder.Exists || folder.LinkTarget != null)
                    {
                        continue;
                    }

                    foreach (var stored in folder.EnumerateDirectories())
                    {
                        ct.ThrowIfCancellationRequested();
                        if (unfinished.Any(id => stored.Name.EndsWith(id, StringComparison.Ordinal))) continue;
                        await RemoveIfExpiredAsync(db, stored, cutoffUtc, ct);
                    }
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
                {
                    logger.LogWarning(ex, "Could not look through recycle bin folder {Bin}", LogRedaction.SanitizeFilePath(bin));
                }
            }
        }

        private async Task RemoveIfExpiredAsync(ListenArrDbContext db, DirectoryInfo stored, DateTime cutoffUtc, CancellationToken ct)
        {
            try
            {
                var markerPath = Path.Combine(stored.FullName, MarkerFileName);
                if (stored.LinkTarget != null || !File.Exists(markerPath))
                {
                    return;
                }

                var marker = JsonSerializer.Deserialize<Marker>(await File.ReadAllTextAsync(markerPath, ct));
                if (marker == null || marker.RecycledAtUtc == default || marker.RecycledAtUtc > cutoffUtc)
                {
                    return;
                }

                // By name and not by full path: the library may reach this folder through another drive letter.
                var name = stored.Name;
                if (await db.AudiobookFiles.AnyAsync(file => file.Path != null && file.Path.Contains(name), ct))
                {
                    logger.LogWarning("Kept {Folder} because the library uses a file in it", LogRedaction.SanitizeFilePath(stored.FullName));
                    return;
                }

                // Only what this class put here is deleted. The marker goes last, so a file that is in
                // use leaves a folder that is still recognised next time.
                foreach (var file in marker.Files ?? [])
                {
                    var path = Path.GetFullPath(Path.Combine(stored.FullName, file.StoredAs));
                    if (!RecycleBinPaths.IsSameOrInside(path, stored.FullName))
                    {
                        throw new IOException("The recycle bin record names a file outside its own folder.");
                    }

                    File.Delete(path);
                    File.Delete(path + ".partial");
                }

                File.Delete(markerPath);
                foreach (var directory in stored.EnumerateDirectories("*", SearchOption.AllDirectories)
                    .OrderByDescending(directory => directory.FullName.Length)
                    .ToList()
                    .Append(stored))
                {
                    if (!directory.EnumerateFileSystemInfos().Any())
                    {
                        directory.Delete();
                    }
                }

                logger.LogInformation("Deleted the replaced copy in {Folder} after its keep period", LogRedaction.SanitizeFilePath(stored.FullName));
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException or ArgumentException)
            {
                logger.LogWarning(ex, "Could not clean up {Folder} in the recycle bin", LogRedaction.SanitizeFilePath(stored.FullName));
            }
        }
    }
}
