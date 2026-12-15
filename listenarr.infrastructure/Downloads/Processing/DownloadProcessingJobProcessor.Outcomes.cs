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
using Listenarr.Application.Common.Exceptions;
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
        /// How many files this download was already putting in place as the book's first copy, or 0. An
        /// interrupted first import must be finished, not judged against its own unfinished copy.
        /// </summary>
        private static async Task<int> CountFirstImportAsync(
            IServiceProvider services,
            DownloadProcessingJob job,
            IDownloadService downloadService,
            Download download,
            Audiobook audiobook,
            List<string> files,
            CancellationToken cancellationToken)
        {
            if (job.JobData.ContainsKey(DownloadProcessingJob.PendingSwapKey))
            {
                // The book's own files are still hidden, so it could look as if it had none.
                throw new ApplicationConflictException(ReplacementOutcome.Retry,
                    "The files from an interrupted replacement are still being put back.");
            }

            var existing = await services.GetRequiredService<IAudiobookFileRepository>()
                .GetByAudiobookIdAsync(audiobook.Id, cancellationToken);
            var (recorded, started) = ReadFirstImport(download);
            if (existing.Count == 0)
            {
                await EnsureNothingHiddenAsync(services, audiobook, cancellationToken);
                // Moved files are no longer in the download on a second attempt, so keep the larger list.
                var audio = files.Where(FileUtils.IsAudioFile).ToList();
                if (audio.Count >= (FirstImportSources(download)?.Count ?? 0))
                {
                    download.SetMetadata(Download.FirstImportSourcesMetadataKey, string.Join('\n', audio.Select(path =>
                        string.Create(CultureInfo.InvariantCulture, $"{new FileInfo(path).Length}|{path}"))));
                }

                var planned = Math.Max(recorded, Math.Max(1, audio.Count));
                download.SetMetadata(Download.FirstImportMetadataKey,
                    string.Create(CultureInfo.InvariantCulture, $"{planned}|{DateTime.UtcNow:O}"));
                await downloadService.UpdateAsync(download);
                return planned;
            }

            if (recorded == 0 || existing.Any(file => file.CreatedAt > started
                && file.Source?.StartsWith("manual", StringComparison.OrdinalIgnoreCase) == true))
            {
                return 0;
            }

            // If another download has since supplied the book, this one is an upgrade like any other.
            var downloads = await services.GetRequiredService<IDownloadRepository>()
                .GetByAudiobookIdAsync(audiobook.Id, cancellationToken);
            return downloads.Any(other => other.Id != download.Id
                && other.Status == DownloadStatus.Moved
                && other.LastImportedAt > started) ? 0 : recorded;
        }

        // Another download's replacement of this book can have been cut off as well.
        private static async Task EnsureNothingHiddenAsync(
            IServiceProvider services,
            Audiobook audiobook,
            CancellationToken cancellationToken)
        {
            var jobs = services.GetRequiredService<IDownloadProcessingJobRepository>();
            foreach (var other in await services.GetRequiredService<IDownloadRepository>()
                .GetByAudiobookIdAsync(audiobook.Id, cancellationToken))
            {
                if ((await jobs.GetByDownloadIdAsync(other.Id)).Any(job => job.JobData.ContainsKey(DownloadProcessingJob.PendingSwapKey)))
                {
                    throw new ApplicationConflictException(ReplacementOutcome.Retry,
                        "The files from an interrupted replacement are still being put back.");
                }
            }
        }

        private static (int Files, DateTime Started) ReadFirstImport(Download download) =>
            download.GetMetadataString(Download.FirstImportMetadataKey)?.Split('|') is { Length: 2 } parts
            && int.TryParse(parts[0], NumberStyles.None, CultureInfo.InvariantCulture, out var count)
            && DateTime.TryParse(parts[1], CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var started)
                ? (count, started)
                : (0, DateTime.MinValue);

        private static List<ImportSourceFile>? FirstImportSources(Download download)
        {
            if (download.GetMetadataString(Download.FirstImportSourcesMetadataKey) is not { Length: > 0 } recorded)
            {
                return null;
            }

            var sources = new List<ImportSourceFile>();
            foreach (var line in recorded.Split('\n'))
            {
                var separator = line.IndexOf('|', StringComparison.Ordinal);
                if (separator > 0 && long.TryParse(line.AsSpan(0, separator), NumberStyles.None, CultureInfo.InvariantCulture, out var length))
                {
                    sources.Add(new ImportSourceFile(line[(separator + 1)..], length));
                }
            }

            return sources.Count > 0 ? sources : null;
        }

        /// <summary>
        /// Whether the files missing from the download are the ones its interrupted first import has already
        /// moved into the library. Torrent clients go on listing them.
        /// </summary>
        private static async Task<bool> IsRestOfFirstImportAsync(
            IServiceProvider services,
            Download download,
            Audiobook audiobook,
            List<string> reported,
            List<string> present,
            CancellationToken cancellationToken)
        {
            var planned = ReadFirstImport(download).Files;
            if (planned == 0 || FirstImportSources(download) is not { } sources)
            {
                return false;
            }

            // A Usenet job lists only what is still in its folder, so what is missing comes from the record.
            var recorded = sources.Select(source => source.Path).ToHashSet(StringComparer.OrdinalIgnoreCase);
            if (recorded.IsSubsetOf(present)
                || reported.Concat(present).Where(FileUtils.IsAudioFile).Any(path => !recorded.Contains(path)))
            {
                return false;
            }

            var existing = await services.GetRequiredService<IAudiobookFileRepository>()
                .GetByAudiobookIdAsync(audiobook.Id, cancellationToken);
            return existing.Count(file => File.Exists(file.CanonicalPath ?? file.Path)) + present.Count(FileUtils.IsAudioFile) >= planned;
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
