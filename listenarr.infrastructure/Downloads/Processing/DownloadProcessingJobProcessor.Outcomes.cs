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
using System.Text.Json;

namespace Listenarr.Infrastructure.Downloads.Processing
{
    public partial class DownloadProcessingJobProcessor
    {
        private async Task SkipQualityAsync(
            IServiceProvider services,
            DownloadProcessingJob job,
            Download download,
            Audiobook audiobook,
            List<ImportResult> results,
            string correlationId,
            CancellationToken cancellationToken)
        {
            try
            {
                await services.GetRequiredService<IImportFinalizationService>()
                    .SkipQualityAsync(job.Id, correlationId, results, cancellationToken);
            }
            catch (Listenarr.Application.Common.PersistenceException ex)
            {
                // Check for a committed skip before saving any stale in-memory state.
                var jobService = services.GetRequiredService<IDownloadProcessingJobService>();
                var current = await jobService.GetJobAsync(job.Id);
                if (current?.Status == ProcessingJobStatus.Processing)
                {
                    logger.LogWarning(ex, "Could not record quality rejection for job {JobId}", job.Id);
                    await ScheduleRetryAsync(current, jobService, services.GetRequiredService<IHistoryRepository>(),
                        download, audiobook, correlationId, "Unable to save quality rejection", cancellationToken);
                    return;
                }
            }

            await BlockRejectedReleaseAsync(services, download, results.FirstOrDefault()?.Message ?? "Not an upgrade");
        }

        /// <summary>
        /// Stop the next search from fetching a release again after its files turned out not to be an
        /// upgrade. Without this, a listing that overstates its bitrate is downloaded on every cycle.
        /// </summary>
        private async Task BlockRejectedReleaseAsync(IServiceProvider services, Download download, string reason)
        {
            try
            {
                await FailedDownloadBlocker.BlockAsync(services.GetRequiredService<IBlocklistService>(), download, reason);
            }
            catch (Exception ex) when (ex is not OperationCanceledException && ex is not OutOfMemoryException && ex is not StackOverflowException)
            {
                // The rejection itself is already saved; a missing blocklist row must not undo it.
                logger.LogWarning(ex, "Could not blocklist rejected release for download {DownloadId}", download.Id);
            }
        }

        private static async Task RecordFileResultsAsync(
            IHistoryRepository historyRepository,
            DownloadProcessingJob job,
            Download download,
            Audiobook audiobook,
            List<ImportResult> results,
            string correlationId,
            CancellationToken cancellationToken)
        {
            foreach (var result in results)
            {
                var outcome = string.IsNullOrWhiteSpace(result.SourcePath) || string.IsNullOrWhiteSpace(result.FinalPath)
                    ? HistoryOutcome.Skipped
                    : HistoryOutcome.Succeeded;
                var eventType = outcome == HistoryOutcome.Skipped
                    ? HistoryEvents.FileSkipped
                    : result.Action == Listenarr.Domain.Audiobooks.Enumerations.FileAction.Move
                        ? HistoryEvents.FileMoved
                        : HistoryEvents.FileCopied;
                await historyRepository.AddAsync(new History
                {
                    AudiobookId = audiobook.Id,
                    AudiobookTitle = audiobook.Title,
                    SourceTitle = Path.GetFileName(result.FinalPath ?? result.SourcePath ?? download.Title),
                    DownloadId = download.Id.ToUpperInvariant(),
                    DownloadClientId = download.DownloadClientId,
                    EventType = eventType,
                    Outcome = outcome,
                    Source = "DownloadImport",
                    Message = result.Message ?? $"{result.Action} completed",
                    Timestamp = DateTime.UtcNow,
                    CorrelationId = correlationId,
                    Data = JsonSerializer.Serialize(new
                    {
                        JobId = job.Id,
                        result.Action,
                        result.RequestedAction,
                        result.EffectiveAction,
                        result.SourceDisposition,
                        result.WarningCode,
                        result.SourcePath,
                        result.FinalPath,
                        result.WasRegisteredToAudiobook
                    })
                }, cancellationToken);
            }
        }
    }
}
