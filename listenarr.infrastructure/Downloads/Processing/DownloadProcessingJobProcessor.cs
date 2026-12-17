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
using Listenarr.Application.Common.Exceptions;
using Microsoft.Extensions.Logging;
using Microsoft.Extensions.DependencyInjection;
using System.Security.Cryptography;
using System.Text;

namespace Listenarr.Infrastructure.Downloads.Processing
{
    /// <summary>
    /// Process the download processing jobs queued
    /// </summary>
    public partial class DownloadProcessingJobProcessor(
        IServiceScopeFactory scopeFactory,
        ILogger<DownloadProcessingJobProcessor> logger,
        IAppMetricsService metrics,
        IScanQueueService scanQueueService,
        ILibraryFilesystemReadiness filesystemReadiness) : BackgroundService, IDownloadImportProcessor
    {
        private readonly TimeSpan _processingInterval = TimeSpan.FromSeconds(10); // Check every 10 seconds

        protected override async Task ExecuteAsync(CancellationToken stoppingToken)
        {
            logger.LogInformation("Download Processing Background Service waiting for library filesystem initialization");
            await filesystemReadiness.WaitUntilReadyAsync(stoppingToken);
            logger.LogInformation("Download Processing Background Service started");

            // On startup, reset any jobs stuck in Processing status (from previous crash/restart)
            try
            {
                using var scope = scopeFactory.CreateScope();
                var downloadProcessingJobService = scope.ServiceProvider.GetRequiredService<IDownloadProcessingJobService>();
                await downloadProcessingJobService.ResetStuckJobsAsync(stoppingToken);
            }
            catch (OperationCanceledException) when (stoppingToken.IsCancellationRequested)
            {
                logger.LogInformation("Download processing startup reset canceled during shutdown");
            }
            catch (OperationCanceledException ex)
            {
                logger.LogWarning(ex, "Download processing startup reset canceled/timed out; continuing");
            }
            catch (Exception ex) when (ex is not OperationCanceledException && ex is not OutOfMemoryException && ex is not StackOverflowException)
            {
                logger.LogError(ex, "Failed to reset stuck jobs on startup");
            }

            while (!stoppingToken.IsCancellationRequested)
            {
                try
                {
                    await ProcessQueueAsync(stoppingToken);
                }
                catch (OperationCanceledException) when (stoppingToken.IsCancellationRequested)
                {
                    break;
                }
                catch (OperationCanceledException ex)
                {
                    logger.LogWarning(ex, "Download processing cycle canceled/timed out; continuing");
                }
                catch (Exception ex) when (ex is not OperationCanceledException && ex is not OutOfMemoryException && ex is not StackOverflowException)
                {
                    logger.LogError(ex, "Error processing download queue");
                }

                try
                {
                    await Task.Delay(_processingInterval, stoppingToken);
                }
                catch (OperationCanceledException)
                {
                    break;
                }
            }

            logger.LogInformation("Download Processing Background Service stopped");
        }

        public async Task ProcessQueueAsync(CancellationToken cancellationToken)
        {
            await filesystemReadiness.WaitUntilReadyAsync(cancellationToken);

            using var scope = scopeFactory.CreateScope();
            var downloadProcessingJobService = scope.ServiceProvider.GetRequiredService<IDownloadProcessingJobService>();
            var downloadRepository = scope.ServiceProvider.GetRequiredService<IDownloadRepository>();
            var downloadService = scope.ServiceProvider.GetRequiredService<IDownloadService>();

            var job = await downloadProcessingJobService.GetNextJobAsync();
            if (job == null)
            {
                return;
            }

            using var logScope = logger.BeginScope(new Dictionary<string, object?>
            {
                ["JobId"] = job.Id,
                ["DownloadId"] = job.DownloadId,
                ["CorrelationId"] = job.GetOrCreateCorrelationId()
            });
            try
            {
                await ProcessJobAsync(job, cancellationToken);
            }
            catch (DownloadProcessingException exception)
            {
                logger.LogError($"Job {job.Id} failed: {exception.Message}");
                await downloadProcessingJobService.UpdateJobAsync(job.MarkAsFailed(exception.Message));
            }
            catch (Exception exception) when (!cancellationToken.IsCancellationRequested
                && exception is not (OutOfMemoryException or StackOverflowException))
            {
                // A download client that does not answer in time is reported as a cancellation, and counts too.
                // Left as it was, the job would look busy until the next restart and block searches for the book.
                logger.LogError(exception, "Import job {JobId} stopped unexpectedly", job.Id);
                await downloadProcessingJobService.UpdateJobAsync(
                    job.ScheduleRetry($"The import stopped unexpectedly: {exception.Message}"));
            }

            if (job.Status == ProcessingJobStatus.Failed)
            {
                // Unable to process import job and retries exceeded
                var download = await downloadRepository.GetByIdAsync(job.DownloadId);
                if (download == null)
                {
                    logger.LogError($"Download {job.DownloadId} disappeared after job {job.Id} failed");
                    return;
                }

                await downloadService.UpdateAsync(
                    download.Blocked(
                        "Unable to import the download",
                        $"See the log of job {job.Id} for more information"));
            }
        }

        /// <summary>
        /// Make sure the job is consistent, recover all related files and 
        /// send them for processing to IDownloadImportService
        /// </summary>
        /// <param name="job"></param>
        /// <param name="cancellationToken"></param>
        /// <returns></returns>
        /// <exception cref="DownloadProcessingException"></exception>
        public async Task ProcessJobAsync(DownloadProcessingJob job, CancellationToken cancellationToken)
        {
            logger.LogInformation($"Processing job {job.Id} for download {job.DownloadId}: {job.JobType}");

            using var scope = scopeFactory.CreateScope();
            var downloadRepository = scope.ServiceProvider.GetRequiredService<IDownloadRepository>();
            var downloadProcessingJobService = scope.ServiceProvider.GetRequiredService<IDownloadProcessingJobService>();
            var download = await downloadRepository.GetByIdAsync(job.DownloadId);
            if (download == null)
            {
                throw new DownloadProcessingException($"The download {job.DownloadId} does not exist anymore");
            }

            if (download.Status is DownloadStatus.Moved or DownloadStatus.QualitySkipped)
            {
                if (download.Status == DownloadStatus.QualitySkipped)
                {
                    job.SetCheckpoint(HistoryEvents.QualitySkipped);
                    job.AddLogEntry($"Download {download.Id} was skipped by quality policy; completing stale job without work");
                }
                else
                {
                    job.AddLogEntry($"Download {download.Id} is already imported; completing stale import job without work");
                }
                await downloadProcessingJobService.UpdateJobAsync(job.MarkAsCompleted());
                return;
            }

            if (!download.AwaitsImportation())
            {
                throw new DownloadProcessingException($"Inconsistency: Download {download.Id} is not ready for importation. Current status: {download.Status}");
            }

            // A download client is asked for its files below, and may not have named a folder before.
            var isDirectDownload = string.Equals(download.DownloadClientId, DirectDownloadMetadataKeys.ClientId, StringComparison.OrdinalIgnoreCase);
            if (isDirectDownload && string.IsNullOrEmpty(download.DownloadPath))
            {
                throw new DownloadProcessingException($"Inconsistency: Download {download.Id} has no path set");
            }

            if (download.AudiobookId == null)
            {
                throw new DownloadProcessingException($"Inconsistency: Download {download.Id} has no audiobook related to it");
            }

            if (download.DownloadClientId == null)
            {
                throw new DownloadProcessingException($"Inconsistency: Download {download.Id} has no download client");
            }

            var audiobookRepository = scope.ServiceProvider.GetRequiredService<IAudiobookRepository>();
            var audiobook = await audiobookRepository.GetByIdAsync((int)download.AudiobookId);
            if (audiobook == null)
            {
                throw new DownloadProcessingException($"Inconsistency: Download {download.Id}'s audiobook {download.AudiobookId} cannot be retrieved");
            }

            DownloadClientConfiguration? client = null;
            if (!isDirectDownload)
            {
                var configurationService = scope.ServiceProvider.GetRequiredService<IConfigurationService>();
                client = await configurationService.GetDownloadClientConfigurationAsync(download.DownloadClientId);
                if (client == null)
                {
                    throw new DownloadProcessingException($"Inconsistency: Download {download.Id}'s client {download.DownloadClientId} cannot be retrieved");
                }
            }

            var downloadService = scope.ServiceProvider.GetRequiredService<IDownloadService>();
            var historyRepository = scope.ServiceProvider.GetRequiredService<IHistoryRepository>();
            var correlationId = job.GetOrCreateCorrelationId();

            await downloadService.UpdateAsync(download.Importing());
            await downloadProcessingJobService.UpdateJobAsync(job.MarkAsProcessing());
            await RecordHistoryAsync(
                historyRepository,
                download,
                audiobook,
                HistoryEvents.ImportStarted,
                HistoryOutcome.Requested,
                correlationId,
                $"Import attempt {job.RetryCount + 1} started",
                new Dictionary<string, object> { ["JobId"] = job.Id, ["Attempt"] = job.RetryCount + 1 },
                cancellationToken);

            if (!job.HasCheckpoint("FilesImported"))
            {
                if (isDirectDownload && !File.Exists(download.DownloadPath) && !Directory.Exists(download.DownloadPath))
                {
                    metrics.Increment("processing.source_missing");
                    await RetryOrWaitAsync(job, downloadProcessingJobService, historyRepository, download, audiobook,
                        correlationId, $"Direct-download source path not found at processing time: {download.DownloadPath}", null, cancellationToken);
                    return;
                }

                QueueItem queueItem;
                List<string> files;
                try
                {
                    var downloadItemService = scope.ServiceProvider.GetRequiredService<IDownloadItemService>();
                    // External client DownloadPath may be stale or missing. Client-specific
                    // import resolvers own recovery from queue/history before the processor
                    // decides the source is unavailable.
                    queueItem = await downloadItemService.GetImportItemAsync(download, cancellationToken);
                    if (queueItem?.SourceFiles == null)
                    {
                        await RetryOrWaitAsync(job, downloadProcessingJobService, historyRepository, download, audiobook,
                            correlationId, isDirectDownload
                                ? "Unable to resolve the local direct-download file"
                                : "Unable to fetch the download from the download client", queueItem, cancellationToken);
                        return;
                    }

                    // Later steps, such as tidying up the download folder, go by this.
                    if (string.IsNullOrEmpty(download.DownloadPath)) download.DownloadPath = queueItem.ContentPath ?? string.Empty;
                    job.AddLogEntry($"Resolved {queueItem.SourceFiles.Count} file(s) for import");
                    files = [.. queueItem.SourceFiles.Where(File.Exists)];
                    job.AddLogEntry($"{files.Count} file(s) remaining after checking which ones are effectively on disk");
                }
                catch (Exception exception) when (!cancellationToken.IsCancellationRequested
                    && exception is DownloadProcessingException or OperationCanceledException)
                {
                    await RetryOrWaitAsync(job, downloadProcessingJobService, historyRepository, download, audiobook,
                        correlationId, exception.Message, null, cancellationToken);
                    return;
                }

                if ((files.Count == 0 || files.Count != queueItem.SourceFiles.Count)
                    && !await IsRestOfFirstImportAsync(scope.ServiceProvider, download, audiobook, queueItem.SourceFiles, files, cancellationToken))
                {
                    var reason = files.Count == 0
                        ? "No importable files found"
                        : "Files reported by the download client and files on disk do not match";
                    await RetryOrWaitAsync(job, downloadProcessingJobService, historyRepository, download, audiobook,
                        correlationId, reason, queueItem, cancellationToken);
                    return;
                }

                job.SourceReached();
                List<ImportResult> results;
                try
                {
                    var downloadImportService = scope.ServiceProvider.GetRequiredService<IDownloadImportService>();
                    var retainSource = !isDirectDownload && queueItem.CanMoveFiles != true
                        || bool.TryParse(download.GetMetadataString(Download.ImportSourceRetentionRequiredMetadataKey), out var persistedRetention) && persistedRetention
                        || job.TryGetJobDataString(Download.ImportSourceRetentionRequiredMetadataKey, out var retainedJobValue)
                            && bool.TryParse(retainedJobValue, out var retainedJob) && retainedJob;
                    if (retainSource)
                    {
                        // Persist before publication so retry/restart cannot upgrade a
                        // retained operation into destructive Move when client state changes.
                        download.SetMetadata(Download.ImportSourceRetentionRequiredMetadataKey, true);
                        job.JobData[Download.ImportSourceRetentionRequiredMetadataKey] = true;
                        await downloadProcessingJobService.UpdateJobAsync(job);
                        await downloadService.UpdateAsync(download);
                    }
                    var firstImportFiles = await CountFirstImportAsync(
                        scope.ServiceProvider, job, downloadService, download, audiobook, files, cancellationToken);
                    var importOptions = new DownloadImportOptions(
                        ForceArchiveExtraction: isDirectDownload && string.Equals(
                            download.GetMetadataString(DirectDownloadMetadataKeys.RequiresArchiveExtraction),
                            bool.TrueString,
                            StringComparison.OrdinalIgnoreCase),
                        CompatibilityBatchId: ResolveCompatibilityBatchId(job.Id),
                        ForceCopyAndRetainSource: retainSource, ProcessingJob: job,
                        ApprovedFiles: download.GetMetadataString(Download.ReplacementApprovedMetadataKey),
                        FirstImportFileCount: firstImportFiles,
                        FirstImportSources: FirstImportSources(download));
                    // Nothing is left when every file was already moved before the import was cut off.
                    results = files.Count == 0 ? [] : await downloadImportService.ImportDownloadFilesAsync(
                        audiobook,
                        files,
                        cancellationToken,
                        importOptions);
                }
                catch (InvalidOperationException exception)
                {
                    await FailImportAsync(job, downloadProcessingJobService, historyRepository, download, audiobook,
                        correlationId, exception.Message, cancellationToken);
                    return;
                }
                catch (ApplicationConflictException exception)
                {
                    if (ReplacementOutcome.CanBeApproved(exception.Code))
                    {
                        await OfferApprovalAsync(scope.ServiceProvider, download, audiobook, cancellationToken);
                    }
                    await HandleImportConflictAsync(exception, job, downloadProcessingJobService, historyRepository,
                        downloadService, download, audiobook, correlationId, cancellationToken);
                    if (exception.Code == ReplacementOutcome.Review)
                    {
                        await BlockRejectedReleaseAsync(scope.ServiceProvider, download, exception.Message);
                    }
                    return;
                }

                foreach (var result in results)
                {
                    if (!string.IsNullOrEmpty(result.Message)) job.AddLogEntry(result.Message);
                }

                var failedResults = results.Where(result => !result.Success).ToList();
                if (failedResults.Count > 0)
                {
                    await FailImportAsync(job, downloadProcessingJobService, historyRepository, download, audiobook,
                        correlationId, "Unable to import at least one file for the job (see the log entries)",
                        cancellationToken, failedResults);
                    return;
                }

                if (ImportResult.AllQualitySkipped(results))
                {
                    await SkipQualityAsync(scope.ServiceProvider, job, download, audiobook, results, correlationId, cancellationToken);
                    return;
                }

                var wasRegisteredToAudiobook = results.Any(result => result.WasRegisteredToAudiobook);
                if (!wasRegisteredToAudiobook)
                {
                    var audiobookFileRepository = scope.ServiceProvider.GetRequiredService<IAudiobookFileRepository>();
                    var existingAudiobookFiles = await audiobookFileRepository.GetByAudiobookIdAsync(audiobook.Id, cancellationToken);
                    if (existingAudiobookFiles.Count <= 0)
                    {
                        await FailImportAsync(job, downloadProcessingJobService, historyRepository, download, audiobook,
                            correlationId, "No audio files were registered after file import", cancellationToken);
                        return;
                    }
                }

                await RecordFileResultsAsync(historyRepository, job, download, audiobook, results, correlationId, cancellationToken);

                job.JobData[Download.SourceRetainedMetadataKey] = results.Any(result =>
                    !string.IsNullOrWhiteSpace(result.SourcePath)
                        && result.SourceDisposition != ImportSourceDisposition.Retired);
                job.SetCheckpoint("FilesImported", results.Count);
                await downloadProcessingJobService.UpdateJobAsync(job);
            }

            if (!job.HasCheckpoint("ClientMarkedImported"))
            {
                if (isDirectDownload)
                {
                    // There is no external client history to mark for DDLs. The
                    // local staged file is already under Listenarr's ownership.
                    job.SetCheckpoint("ClientMarkedImported");
                    await downloadProcessingJobService.UpdateJobAsync(job);
                }
                else
                {
                    var downloadClientGateway = scope.ServiceProvider.GetRequiredService<IDownloadClientGateway>();
                    if (!await downloadClientGateway.MarkItemAsImportedAsync(client!, download, cancellationToken))
                    {
                        await ScheduleRetryAsync(job, downloadProcessingJobService, historyRepository, download, audiobook,
                            correlationId, $"Unable to mark the item imported in client {client!.Id}", cancellationToken);
                        return;
                    }

                    job.SetCheckpoint("ClientMarkedImported");
                    await downloadProcessingJobService.UpdateJobAsync(job);
                }
            }

            if (!job.HasCheckpoint("ScanEnqueued"))
            {
                Guid scanJobId;
                try
                {
                    scanJobId = job.HasCheckpoint("ReleaseUpgraded")
                        ? await scanQueueService.EnqueueScanAsync(new ScanEnqueueCommand(
                            audiobook, CorrelationId: correlationId, DownloadId: download.Id,
                            IsAuthoritativeScope: false, TrackedFilesOnly: true))
                        : await scanQueueService.EnqueueScanAsync(
                            audiobook, correlationId: correlationId, downloadId: download.Id);
                }
                catch (Exception exception) when (exception is not (OperationCanceledException or OutOfMemoryException or StackOverflowException))
                {
                    await ScheduleRetryAsync(job, downloadProcessingJobService, historyRepository, download, audiobook,
                        correlationId, $"Unable to enqueue the post-import library scan: {exception.Message}", cancellationToken);
                    return;
                }
                job.SetCheckpoint("ScanEnqueued", scanJobId.ToString());
                job.AddLogEntry($"Enqueued scan job {scanJobId} for audiobook {audiobook.Id}");
                await downloadProcessingJobService.UpdateJobAsync(job);
                await RecordHistoryAsync(
                    historyRepository,
                    download,
                    audiobook,
                    HistoryEvents.ScanQueued,
                    HistoryOutcome.Succeeded,
                    correlationId,
                    $"Library scan {scanJobId} queued",
                    new Dictionary<string, object> { ["JobId"] = job.Id, ["ScanJobId"] = scanJobId },
                    cancellationToken);
            }

            var finalizationService = scope.ServiceProvider.GetRequiredService<IImportFinalizationService>();
            bool? sourceRetained = job.TryGetJobDataString(
                    Download.SourceRetainedMetadataKey,
                    out var sourceRetainedValue)
                && bool.TryParse(sourceRetainedValue, out var parsedSourceRetained)
                    ? parsedSourceRetained
                    : null;
            try
            {
                await finalizationService.FinalizeAsync(
                    job.Id,
                    download.Id,
                    audiobook.Id,
                    audiobook.Title ?? download.Title,
                    client?.Id ?? download.DownloadClientId,
                    correlationId,
                    sourceRetained,
                    new Dictionary<string, object>
                    {
                        ["JobId"] = job.Id,
                        ["ScanJobId"] = job.TryGetJobDataString("ScanEnqueuedDetail", out var scanId) ? scanId : string.Empty
                    },
                    cancellationToken);
            }
            catch (InvalidOperationException exception)
            {
                await ScheduleRetryAsync(job, downloadProcessingJobService, historyRepository, download, audiobook,
                    correlationId, $"Unable to commit import finalization: {exception.Message}", cancellationToken);
            }
        }

        private static Guid ResolveCompatibilityBatchId(string jobId)
        {
            if (Guid.TryParse(jobId, out var parsed))
            {
                return parsed;
            }

            var hash = SHA256.HashData(
                Encoding.UTF8.GetBytes("download-import:" + jobId));
            return new Guid(hash.AsSpan(0, 16));
        }
    }
}
