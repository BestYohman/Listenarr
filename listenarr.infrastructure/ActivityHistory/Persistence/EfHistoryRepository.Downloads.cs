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
    // History entries name their download only by ID. The download record holds where it came from while it
    // exists; the grab's own History entry keeps the same facts for after the download has been cleaned up.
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
            var facts = downloads
                .GroupBy(download => download.Id.ToUpperInvariant())
                .ToDictionary(
                    group => group.Key,
                    group => ToFacts(group.Key, group.First()),
                    StringComparer.OrdinalIgnoreCase);

            foreach (var grab in await GrabsAsync(wanted, ct))
            {
                var id = grab.DownloadId!.ToUpperInvariant();
                if (!facts.TryGetValue(id, out var known) || known.Indexer == null)
                {
                    facts[id] = FromGrab(id, grab, known);
                }
            }

            return facts;
        }

        public async Task<List<string>> GetDownloadIndexersAsync(CancellationToken ct = default)
        {
            var downloads = await _db.Downloads.AsNoTracking().ToListAsync(ct);
            return downloads
                .Select(download => MetadataText(download, "Source"))
                .Concat((await GrabsAsync(null, ct)).Select(grab => DataText(grab.Data, "Indexer")))
                .OfType<string>()
                .Distinct(StringComparer.OrdinalIgnoreCase)
                .Order(StringComparer.OrdinalIgnoreCase)
                .ToList();
        }

        private async Task<List<string>> DownloadIdsFromIndexerAsync(string indexer, CancellationToken ct)
        {
            var name = indexer.Trim();
            var downloads = await _db.Downloads.AsNoTracking().ToListAsync(ct);
            return downloads
                .Where(download => string.Equals(MetadataText(download, "Source"), name, StringComparison.OrdinalIgnoreCase))
                .Select(download => download.Id.ToUpperInvariant())
                .Concat((await GrabsAsync(null, ct))
                    .Where(grab => string.Equals(DataText(grab.Data, "Indexer"), name, StringComparison.OrdinalIgnoreCase))
                    .Select(grab => grab.DownloadId!.ToUpperInvariant()))
                .Distinct()
                .ToList();
        }

        /// <summary>Grab entries that carry the release's facts, for the given downloads or all of them.</summary>
        private async Task<List<History>> GrabsAsync(List<string>? downloadIds, CancellationToken ct)
        {
            var grabs = _db.History.AsNoTracking()
                .Where(history => history.EventType == HistoryEvents.Grabbed
                    && history.DownloadId != null
                    && history.Data != null);
            if (downloadIds != null)
            {
                grabs = grabs.Where(history => downloadIds.Contains(history.DownloadId!));
            }

            return await grabs.ToListAsync(ct);
        }

        private static HistoryDownloadFacts FromGrab(string downloadId, History grab, HistoryDownloadFacts? known) => new(
            downloadId,
            DataText(grab.Data, "Indexer"),
            known?.Quality ?? DataText(grab.Data, "Quality"),
            known is { Size: > 0 } ? known.Size : long.TryParse(DataText(grab.Data, "Size"), out var size) ? size : 0,
            known?.AudiobookId ?? grab.AudiobookId,
            known?.Protocol);

        private static string? DataText(string? data, string key)
        {
            if (string.IsNullOrWhiteSpace(data))
            {
                return null;
            }

            try
            {
                using var document = System.Text.Json.JsonDocument.Parse(data);
                if (document.RootElement.ValueKind != System.Text.Json.JsonValueKind.Object
                    || !document.RootElement.TryGetProperty(key, out var value))
                {
                    return null;
                }

                var text = value.ToString().Trim();
                return string.IsNullOrEmpty(text) ? null : text;
            }
            catch (System.Text.Json.JsonException)
            {
                return null;
            }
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
