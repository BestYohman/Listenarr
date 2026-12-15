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
using Listenarr.Domain.Common;
using Listenarr.Application.Common;
using Microsoft.Extensions.Logging;
namespace Listenarr.Application.Downloads.Import
{
    public partial class DownloadImportService(
        IFileNamingService fileNamingService,
        IMetadataService metadataService,
        IFileMover fileMover,
        IFilePublicationSourceCapability filePublicationSourceCapability,
        IAudiobookFileService audiobookFileService,
        IArchiveExtractor archiveExtractor,
        IConfigurationService configurationService,
        IRootFolderService rootFolderService,
        ImportDestinationPlanner destinationPlanner,
        IFileSystemSemanticsResolver semanticsResolver,
        ArchiveImportExtractor archiveImportExtractor,
        IAudiobookRepository audiobookRepository,
        IFilesystemMutationCoordinator filesystemMutationCoordinator,
        IAudiobookOperationCoordinator audiobookOperationCoordinator,
        IFileRegistrationRecoveryService fileRegistrationRecoveryService,
        IMoveQueueService moveQueueService,
        ILibraryDirectoryOwnershipStore directoryOwnershipStore,
        ILogger<DownloadImportService> logger,
        IFilePublicationCapabilityResolver? filePublicationCapabilityResolver = null,
        ICompatibilitySourceCleanupCoordinator? compatibilitySourceCleanupCoordinator = null,
        IImportFinalizationService? replacement = null)
        : IDownloadImportService
    {
        private async Task<List<ImportResult>> ImportDownloadFilesCoreAsync(
            Audiobook audiobook,
            List<string> files,
            CancellationToken ct,
            DownloadImportOptions? options,
            IReadOnlyList<FileRegistrationRecoveryReceipt> recoveryReceipts,
            Guid compatibilityBatchId)
        {
            if (string.IsNullOrEmpty(audiobook.BasePath))
            {
                throw new InvalidOperationException($"Audiobook {audiobook.Id} basePath cannot be empty or null");
            }

            var (remainingFiles, recoveredResults) = await ConsumeRecoveredImportsAsync(
                files,
                recoveryReceipts,
                options?.ForceCopyAndRetainSource == true,
                ct);
            files = remainingFiles;
            if (files.Count == 0)
            {
                return recoveredResults;
            }

            var settings = await configurationService.GetApplicationSettingsAsync();
            var expectedBasePath = audiobook.BasePath;
            var destinationResolution = await ResolveDestinationResolutionAsync(
                expectedBasePath,
                ct);
            var destinationSemantics = destinationResolution.Semantics;
            var normalizedBasePath = NormalizeAuthoritativeBasePath(
                expectedBasePath,
                destinationResolution);
            // The live semantics resolver canonicalizes the same directory, including
            // Windows short-name aliases. A lexical equivalence check would reject
            // those supported aliases. Persist only via the expected-source update.
            var destinationOwnershipBoundary = await ResolveDestinationOwnershipBoundaryAsync(
                normalizedBasePath,
                destinationResolution,
                ct);
            if (!string.Equals(expectedBasePath, normalizedBasePath, StringComparison.Ordinal))
            {
                var updated = await audiobookRepository.TryUpdateBasePathAsync(
                    audiobook.Id,
                    expectedBasePath,
                    normalizedBasePath,
                    ct);
                if (!updated)
                {
                    throw new InvalidOperationException(
                        "The audiobook base path changed while the import destination was being resolved.");
                }

                audiobook.BasePath = normalizedBasePath;
            }

            try
            {
                var completedFileAction = settings.CompletedFileAction;
                var forceCopyAndRetainSource = options?.ForceCopyAndRetainSource == true;
                var operationScope = forceCopyAndRetainSource
                    ? "download-import-retain-source" : "download-import";

                if (settings.ExtractArchives || options?.ForceArchiveExtraction == true)
                {
                    (files, completedFileAction) = await ExpandArchivesAsync(audiobook.Id, files, settings, completedFileAction);
                }

                var results = recoveredResults;
                var candidateFiles = files.Where(file => !FileUtils.IsBlacklistedFile(file, settings.ImportBlacklistExtensions)).ToList();
                var sourceRootPath = FileUtils.GetCommonDirectory(candidateFiles);
                FileSystemPathSemantics? sourceSemantics = null;
                var sourcePathComparer = StringComparer.Ordinal;
                if (!string.IsNullOrWhiteSpace(sourceRootPath))
                {
                    sourceSemantics = await ResolvePathSemanticsAsync(
                        sourceRootPath,
                        "Source filesystem identity is unavailable.",
                        ct);
                    sourcePathComparer = sourceSemantics.Value.Comparer;
                }
                var sourceFiles = candidateFiles.Distinct(sourcePathComparer).ToList();
                var companionSourceRoots = ImportCompanionDestinationResolver.ResolveRoots(sourceFiles, archiveImportExtractor.ExtractionRoots, sourceSemantics);
                var plannedAudioFiles = MultiFileImportPlanner.BuildPlans(
                    sourceFiles.Where(FileUtils.IsAudioFile).Select(f => (f, (string?)null)),
                    sourcePathComparer);
                var planByPath = plannedAudioFiles.ToDictionary(p => p.FullPath, sourcePathComparer);
                var numberedFiles = PlanWholeRelease(plannedAudioFiles, options?.FirstImportSources, sourcePathComparer);
                var diskNumbersForNaming = MultiFileImportPlanner.BuildStableNamingNumbers(numberedFiles, p => p.DiskNumberHint, sourcePathComparer);
                var chapterNumbersForNaming = MultiFileImportPlanner.BuildStableNamingNumbers(numberedFiles, p => p.ChapterNumberHint, sourcePathComparer);
                var isMultiFileBatch = plannedAudioFiles.Count > 1 || options?.FirstImportFileCount > 1;
                var usedDestinations = new HashSet<string>(destinationSemantics.Comparer);
                var orderedFiles = plannedAudioFiles.Select(p => p.FullPath)
                    .Concat(sourceFiles.Where(f => !planByPath.ContainsKey(f)))
                    .ToList();
                var compatibilityBatchManifest =
                    completedFileAction == FileAction.Move && orderedFiles.Count > 0
                        ? CompatibilityBatchManifest.Create(orderedFiles)
                        : (CompatibilityBatchManifest?)null;

                try
                {
                    // Decide before publishing any chapter. Keep the source proof paired
                    // with the metadata so publication verifies the same file we inspected.
                    var inspected = new Dictionary<string, (FilePublicationSourceProof Proof, AudioMetadata? Metadata)>(sourcePathComparer);
                    var profile = audiobook.QualityProfile;
                    // Only the worker has a durable job to journal a replacement. Standalone
                    // publication and recovery calls must never retire an existing release.
                    var finishing = IsFinishingFirstImport(audiobook, options);
                    var replacing = options?.ProcessingJob != null && plannedAudioFiles.Count > 0 &&
                        audiobook.Files is { Count: > 0 } && recoveredResults.Count == 0 &&
                        // Finishing an interrupted first import adds the missing parts. Comparing the
                        // release with its own half-copied files would reject it or throw those away.
                        !finishing;
                    var approved = replacing && options!.ApprovedFiles == Download.FileSignature(audiobook.Files!.Select(file => file.Id));
                    if (replacing && !approved && profile is { UpgradeAllowed: false })
                    {
                        throw Stop(ReplacementOutcome.Hold, "You already have this book, and its quality profile has upgrades switched off.");
                    }

                    List<UpgradeFile> upgrades = [], originals = [];
                    if (!finishing && ResolveBestExistingQuality(audiobook, profile) is { } existing)
                    {
                        var anyBetter = false;
                        foreach (var chapter in plannedAudioFiles)
                        {
                            var source = chapter.FullPath;
                            try
                            {
                                ct.ThrowIfCancellationRequested();
                                var proof = await ResolvePublishableSourceProofAsync(source, ct);
                                if (!proof.HasValue)
                                {
                                    results.Add(ImportResult.ImportFailure(completedFileAction, source, audiobook.BasePath ?? normalizedBasePath));
                                    return results;
                                }

                                var metadata = settings.EnableMetadataProcessing
                                    ? await metadataService.ExtractFileMetadataAsync(source)
                                    : null;
                                var candidate = ImportQualityEvaluator.FromMetadata(metadata, source);
                                var acceptable = ImportQualityEvaluator.IsAcceptable(candidate, existing, profile);
                                // A replacement is judged as a whole below, unless not one file is any better.
                                anyBetter |= acceptable || profile?.Qualities is { Count: > 0 }
                                    || metadata?.BitRate is not > 0 || existing.BitrateBitsPerSecond is not > 0;
                                var isLast = chapter == plannedAudioFiles[^1];
                                if (!approved && !acceptable && (!replacing || isLast && !anyBetter))
                                {
                                    var reason = $"Batch skipped because candidate quality '{ImportQualityEvaluator.Describe(candidate, profile)}' " +
                                        $"is not better than existing '{ImportQualityEvaluator.Describe(existing, profile)}'";
                                    logger.LogInformation("Skipping import for audiobook {AudiobookId}: {Reason}", audiobook.Id, reason);
                                    results.AddRange(orderedFiles.Select(path => ImportResult.QualitySkip(reason, path)));
                                    return results;
                                }

                                inspected[source] = (proof.Value, metadata);
                            }
                            catch (Exception exception) when (exception is not (OperationCanceledException or OutOfMemoryException or StackOverflowException))
                            {
                                results.Add(ImportResult.Exception(exception, source));
                                return results;
                            }
                        }
                    }

                    if (replacing)
                    {
                        originals = await InspectOriginalsAsync(audiobook, settings.EnableMetadataProcessing, ct);
                        if (!CanReplace(audiobook, originals, [.. inspected.Values.Select(x => x.Metadata)], profile, options, approved))
                        {
                            return [.. orderedFiles.Select(path => ImportResult.QualitySkip(
                                "Batch skipped because the entire release is not a strict quality upgrade", path))];
                        }
                    }

                    var releasedPaths = originals.Select(file => file.Source).ToHashSet(destinationSemantics.Comparer);
                    foreach (var file in orderedFiles)
                    {
                        if (replacing && !FileUtils.IsAudioFile(file)) continue;
                        var fileSourceSemantics = sourceSemantics
                            ?? await ResolvePathSemanticsAsync(
                                file,
                                "Source filesystem identity is unavailable.",
                                ct);
                        if (!FileUtils.IsAudioFile(file))
                        {
                            await ImportCompanionAsync(
                                audiobook, file, results, companionSourceRoots, usedDestinations,
                                fileSourceSemantics, destinationSemantics, destinationOwnershipBoundary,
                                completedFileAction, operationScope, compatibilityBatchId,
                                compatibilityBatchManifest, forceCopyAndRetainSource, ct);
                            continue;
                        }

                        try
                        {
                            var alreadyInspected = inspected.TryGetValue(file, out var inspection);
                            var sourceProof = alreadyInspected
                                ? inspection.Proof
                                : await ResolvePublishableSourceProofAsync(file, ct);
                            if (!sourceProof.HasValue)
                            {
                                results.Add(ImportResult.ImportFailure(
                                    completedFileAction,
                                    file,
                                    audiobook.BasePath ?? normalizedBasePath));
                                continue;
                            }

                            planByPath.TryGetValue(file, out var plan);
                            diskNumbersForNaming.TryGetValue(file, out var namingDiskNumber);
                            chapterNumbersForNaming.TryGetValue(file, out var namingChapterNumber);
                            var candidateMetadata = alreadyInspected
                                ? inspection.Metadata
                                : settings.EnableMetadataProcessing ? await metadataService.ExtractFileMetadataAsync(file) : null;

                            string destDirForFile = audiobook.BasePath ?? normalizedBasePath;
                            var effectiveDiskNumber = namingDiskNumber > 0 ? namingDiskNumber : (candidateMetadata?.DiscNumber ?? plan?.DiskNumberHint);
                            var effectiveChapterNumber = namingChapterNumber > 0 ? namingChapterNumber : (candidateMetadata?.TrackNumber ?? plan?.ChapterNumberHint);
                            if (isMultiFileBatch)
                            {
                                effectiveDiskNumber ??= effectiveChapterNumber;
                                effectiveChapterNumber ??= effectiveDiskNumber;
                            }

                            // Keep collision reservations in this workflow: automatic
                            // retries must reuse the same content-proven destination.
                            var filename = AudiobookDestinationPlanner.RenderFile(
                                settings, fileNamingService, audiobook,
                                Path.GetExtension(file), isMultiFileBatch,
                                media: candidateMetadata, diskNumber: effectiveDiskNumber,
                                chapterNumber: effectiveChapterNumber, fallbackTitle: Path.GetFileNameWithoutExtension(file));

                            if (!destinationPlanner.TryResolve(destDirForFile, filename, destinationSemantics, out var destination))
                            {
                                results.Add(ImportResult.ImportFailure(completedFileAction, file, destDirForFile));
                                logger.LogWarning("Blocked audio import outside audiobook base path. Audiobook {AudiobookId}, Source {Source}, Filename {Filename}, BasePath {BasePath}", audiobook.Id, file, filename, destDirForFile);
                                continue;
                            }

                            var requestedDestination = destination;
                            ImportDestinationReservation? destinationReservation = null;
                            AudiobookFileOwnershipCheckResult? ownership = null;
                            while (true)
                            {
                                destinationReservation = await destinationPlanner.PlanIdempotentOrUniqueAsync(
                                    sourceProof.Value,
                                    requestedDestination,
                                    usedDestinations,
                                    destinationSemantics,
                                    ct,
                                    releasedPaths);
                                destination = destinationReservation.Path;
                                ownership = await audiobookFileService.CheckAudiobookFileOwnershipAsync(
                                    audiobook,
                                    destination,
                                    cancellationToken: ct);
                                if (ownership.Outcome is
                                    AudiobookFileOwnershipCheckOutcome.Available or
                                    AudiobookFileOwnershipCheckOutcome.AlreadyOwnedByAudiobook)
                                {
                                    // A byte-identical existing destination can be
                                    // adopted by this audiobook when no other owner
                                    // claims it. Content proof, not persisted kernel
                                    // identity, establishes idempotent publication.
                                    break;
                                }

                                if (!destinationReservation.ReusesExistingFile)
                                {
                                    results.Add(ImportResult.ImportFailure(
                                        completedFileAction,
                                        file,
                                        destination));
                                    logger.LogWarning(
                                        "Blocked audio import because destination ownership is unavailable. Audiobook {AudiobookId}, Source {Source}, Destination {Destination}, Outcome {Outcome}, Reason {Reason}",
                                        audiobook.Id,
                                        file,
                                        destination,
                                        ownership.Outcome,
                                        ownership.Reason);
                                    destinationReservation = null;
                                    break;
                                }

                                // An existing byte-identical suffix may legitimately
                                // belong to another audiobook. Exclude that occupied
                                // path and continue planning instead of turning a safe
                                // import into an ownership conflict.
                                usedDestinations.Add(destination);
                            }
                            if (destinationReservation == null || ownership == null)
                            {
                                continue;
                            }

                            if (replacing)
                            {
                                if (destinationReservation.ReusesExistingFile ||
                                    ownership.Outcome != AudiobookFileOwnershipCheckOutcome.Available && !releasedPaths.Contains(destination))
                                    throw new InvalidOperationException("Replacement destination is occupied.");
                                await directoryOwnershipStore.EnsureAdditiveHierarchyAsync(
                                    Path.GetDirectoryName(destination)!, destinationOwnershipBoundary, destinationSemantics, ct);
                                upgrades.Add(new(file, destination, sourceProof.Value, candidateMetadata!));
                                ImportDestinationPlanner.Commit(destinationReservation, usedDestinations);
                                continue;
                            }

                            var operationId = FileMoveOperationIdentity.CreateForPaths(
                                operationScope,
                                audiobook.Id,
                                completedFileAction,
                                file,
                                fileSourceSemantics,
                                sourceProof.Value,
                                destination,
                                destinationSemantics);
                            var publicationPlan = await ResolvePublicationPlanAsync(
                                completedFileAction,
                                file,
                                destination,
                                sourceProof.Value,
                                compatibilityBatchId,
                                compatibilityBatchManifest,
                                forceCopyAndRetainSource,
                                ct);
                            if (!publicationPlan.IsAllowed)
                            {
                                results.Add(CreateBlockedImportResult(
                                    publicationPlan,
                                    file,
                                    destination));
                                continue;
                            }

                            var publicationFailure = await PrepareRegisterAndCompletePublicationAsync(
                                    publicationPlan,
                                    file,
                                    destination,
                                    destinationOwnershipBoundary,
                                    destinationSemantics,
                                    operationId,
                                    sourceProof.Value,
                                    audiobook,
                                    ownership,
                                    ct);
                            if (publicationFailure != null)
                            {
                                results.Add(publicationFailure);
                                continue;
                            }

                            ImportDestinationPlanner.Commit(
                                destinationReservation,
                                usedDestinations);
                            results.Add(ImportResult.ImportSuccess(
                                completedFileAction,
                                publicationPlan.EffectiveAction,
                                ToImportSourceDisposition(
                                    publicationPlan.SourceDisposition),
                                file,
                                destination,
                                wasRegisteredToAudiobook: true,
                                publicationPlan.ReasonCode,
                                publicationPlan.Message));
                        }
                        catch (Exception exception) when (exception is not (OperationCanceledException or OutOfMemoryException or StackOverflowException))
                        {
                            results.Add(ImportResult.Exception(exception, file));
                            logger.LogWarning(exception, $"ImportFilesFromDirectory: Failed processing file in directory import: {file}");
                        }
                    }
                    if (replacing)
                    {
                        var complete = upgrades.Count == inspected.Count && results.Count == 0;
                        return await ReplaceAsync(audiobook, options!.ProcessingJob!, upgrades, originals, complete, completedFileAction, ct);
                    }
                }
                catch (Exception exception) when (exception is not (OperationCanceledException or OutOfMemoryException or StackOverflowException or Listenarr.Application.Common.Exceptions.ApplicationConflictException))
                {
                    results.Add(ImportResult.Exception(exception));
                    logger.LogWarning(exception, $"Failed to import files for audiobook {audiobook.Id}");
                }

                return results;
            }
            finally
            {
                archiveImportExtractor.DisposeTemporaryDirectories();
            }
        }
    }
}
