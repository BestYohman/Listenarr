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
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Downloads.Monitoring
{
    public partial class DownloadMonitorProcessor
    {
        /// <summary>
        /// A download is saved as completed before its import is queued. If the app stops in between, its
        /// status never changes again, so nothing else would ever import it.
        /// </summary>
        private async Task EnsureImportIsQueuedAsync(Download download)
        {
            using var scope = scopeFactory.CreateScope();
            var jobs = await scope.ServiceProvider.GetRequiredService<IDownloadProcessingJobRepository>()
                .GetByDownloadIdAsync(download.Id);
            if (jobs is { Count: 0 })
            {
                logger.LogWarning("Download {DownloadId} is complete but was never queued for importing; queueing it now", download.Id);
                await OnDownloadCompleted(download);
            }
        }

        /// <summary>
        /// Enqueue the processing for the given job
        /// </summary>
        /// <param name="download">Download that was completed</param>
        private async Task OnDownloadCompleted(Download download)
        {
            try
            {
                using var scope = scopeFactory.CreateScope();
                var downloadProcessingJobService = scope.ServiceProvider.GetRequiredService<IDownloadProcessingJobService>();
                var historyRepository = scope.ServiceProvider.GetRequiredService<IHistoryRepository>();
                await historyRepository.AddAsync(new History
                {
                    AudiobookId = download.AudiobookId,
                    AudiobookTitle = download.Title,
                    SourceTitle = download.Title,
                    DownloadId = download.Id.ToUpperInvariant(),
                    DownloadClientId = download.DownloadClientId,
                    EventType = HistoryEvents.DownloadCompleted,
                    Outcome = HistoryOutcome.Succeeded,
                    Source = "DownloadMonitor",
                    Message = "Download client reported completion",
                    Timestamp = DateTime.UtcNow,
                    CorrelationId = download.Id.ToUpperInvariant(),
                    Data = System.Text.Json.JsonSerializer.Serialize(new
                    {
                        download.DownloadPath,
                        download.CompletedAt
                    })
                });
                await downloadProcessingJobService.EnqueueAsync(download);
            }
            catch (InvalidOperationException exception)
            {
                logger.LogError($"Unexpected error after a download was detected completed: {exception.Message}, download will not be queued for importing");
            }
        }
    }
}
