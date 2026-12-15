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
using System.Globalization;
using System.Text.Json;
using Listenarr.Domain.Common;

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

        /// <summary>
        /// Which files the book has now, and whether this download was already putting them there. An
        /// interrupted first import must be finished, not judged against its own unfinished copy.
        /// </summary>
        private static async Task<(string ExistingFiles, int FirstImportFiles)> DescribeExistingCopyAsync(
            IServiceProvider services,
            IDownloadService downloadService,
            Download download,
            Audiobook audiobook,
            List<string> files,
            CancellationToken cancellationToken)
        {
            var existing = await services.GetRequiredService<IAudiobookFileRepository>()
                .GetByAudiobookIdAsync(audiobook.Id, cancellationToken);
            var parts = download.GetMetadataString(Download.FirstImportMetadataKey)?.Split('|');
            var started = DateTime.MinValue;
            var recorded = parts is { Length: 2 }
                && int.TryParse(parts[0], NumberStyles.None, CultureInfo.InvariantCulture, out var count)
                && DateTime.TryParse(parts[1], CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out started)
                    ? count
                    : 0;
            if (existing.Count == 0)
            {
                // Moved files are no longer in the download on a second attempt, so keep the larger count.
                var planned = Math.Max(recorded, Math.Max(1, files.Count(FileUtils.IsAudioFile)));
                download.SetMetadata(Download.FirstImportMetadataKey,
                    string.Create(CultureInfo.InvariantCulture, $"{planned}|{DateTime.UtcNow:O}"));
                await downloadService.UpdateAsync(download);
                return (string.Empty, planned);
            }

            var signature = Signature(existing);
            if (recorded == 0)
            {
                return (signature, 0);
            }

            // If another download has since supplied the book, this one is an upgrade like any other.
            var downloads = await services.GetRequiredService<IDownloadRepository>()
                .GetByAudiobookIdAsync(audiobook.Id, cancellationToken);
            var replacedSince = downloads.Any(other => other.Id != download.Id
                && other.Status == DownloadStatus.Moved
                && other.LastImportedAt > started);
            return (signature, replacedSince ? 0 : recorded);
        }

        private static string Signature(IEnumerable<AudiobookFile> files) =>
            Download.FileSignature(files.Select(file => file.Id));

        /// <summary>Record which files a held replacement would replace, so approving it covers only those.</summary>
        private static async Task OfferApprovalAsync(
            IServiceProvider services,
            Download download,
            Audiobook audiobook,
            CancellationToken cancellationToken)
        {
            var existing = await services.GetRequiredService<IAudiobookFileRepository>()
                .GetByAudiobookIdAsync(audiobook.Id, cancellationToken);
            download.Metadata.Remove(Download.ReplacementApprovedMetadataKey);
            download.SetMetadata(Download.ReplacementReviewMetadataKey, Signature(existing));
        }

        /// <summary>Retry a few times, or wait as long as it takes when the files' computer is off.</summary>
        private static async Task RetryOrWaitAsync(
            DownloadProcessingJob job,
            IDownloadProcessingJobService jobService,
            IHistoryRepository historyRepository,
            Download download,
            Audiobook audiobook,
            string correlationId,
            string reason,
            QueueItem? queueItem,
            CancellationToken cancellationToken)
        {
            var path = queueItem?.SourceFiles?.FirstOrDefault()
                ?? queueItem?.ContentPath
                ?? download.GetMetadataString("ClientContentPath")
                ?? download.DownloadPath;
            if (!IsUnreachable(path))
            {
                await ScheduleRetryAsync(job, jobService, historyRepository, download, audiobook,
                    correlationId, reason, cancellationToken);
                return;
            }

            await jobService.UpdateJobAsync(job.WaitForSource(
                $"{reason}. The drive or share holding the download cannot be reached.", DateTime.UtcNow));
        }

        /// <summary>Whether not even the drive or share a path is on can be seen.</summary>
        internal static bool IsUnreachable(string? path)
        {
            var root = string.IsNullOrWhiteSpace(path) ? null : Path.GetPathRoot(path);
            return !string.IsNullOrEmpty(root) && !Directory.Exists(root);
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
