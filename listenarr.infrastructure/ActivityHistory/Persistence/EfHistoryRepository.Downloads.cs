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
using Microsoft.EntityFrameworkCore;

namespace Listenarr.Infrastructure.ActivityHistory.Persistence
{
    // History entries name their download only by ID; the download record holds where it came from.
    public partial class EfHistoryRepository
    {
        public async Task<Dictionary<string, HistoryDownloadFacts>> GetDownloadFactsAsync(
            IEnumerable<string> downloadIds,
            CancellationToken ct = default)
        {
            // History keeps the ID in capitals, the download record as it was made.
            var wanted = downloadIds
                .Where(id => !string.IsNullOrWhiteSpace(id))
                .SelectMany(id => new[] { id, id.ToLowerInvariant(), id.ToUpperInvariant() })
                .Distinct()
                .ToList();
            if (wanted.Count == 0)
            {
                return [];
            }

            var downloads = await _db.Downloads
                .AsNoTracking()
                .Where(download => wanted.Contains(download.Id))
                .ToListAsync(ct);
            return downloads
                .GroupBy(download => download.Id.ToUpperInvariant())
                .ToDictionary(
                    group => group.Key,
                    group => ToFacts(group.Key, group.First()),
                    StringComparer.OrdinalIgnoreCase);
        }

        public async Task<List<string>> GetDownloadIndexersAsync(CancellationToken ct = default)
        {
            var downloads = await _db.Downloads.AsNoTracking().ToListAsync(ct);
            return downloads
                .Select(download => MetadataText(download, "Source"))
                .OfType<string>()
                .Distinct(StringComparer.OrdinalIgnoreCase)
                .Order(StringComparer.OrdinalIgnoreCase)
                .ToList();
        }

        private async Task<List<string>> DownloadIdsFromIndexerAsync(string indexer, CancellationToken ct)
        {
            var downloads = await _db.Downloads.AsNoTracking().ToListAsync(ct);
            return downloads
                .Where(download => string.Equals(
                    MetadataText(download, "Source"),
                    indexer.Trim(),
                    StringComparison.OrdinalIgnoreCase))
                .Select(download => download.Id.ToUpperInvariant())
                .ToList();
        }

        private static HistoryDownloadFacts ToFacts(string downloadId, Download download) => new(
            downloadId,
            MetadataText(download, "Source"),
            MetadataText(download, "Quality"),
            download.TotalSize > 0 ? download.TotalSize : download.ExpectedFileSize ?? 0,
            download.AudiobookId,
            MetadataText(download, "DownloadType"));

        private static string? MetadataText(Download download, string key)
        {
            if (download.Metadata == null || !download.Metadata.TryGetValue(key, out var value) || value == null)
            {
                return null;
            }

            var text = value.ToString()?.Trim();
            return string.IsNullOrEmpty(text) ? null : text;
        }
    }
}
