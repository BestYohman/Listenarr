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
using Microsoft.Extensions.Logging;

namespace Listenarr.Application.Downloads.Import;

public partial class DownloadImportService
{
    /// <summary>Place a cover, cue sheet or text file beside the audio it came with.</summary>
    private async Task ImportCompanionAsync(
        Audiobook audiobook,
        string file,
        List<ImportResult> results,
        ImportCompanionDestinationResolver.CompanionSourceRoots companionSourceRoots,
        HashSet<string> usedDestinations,
        FileSystemPathSemantics fileSourceSemantics,
        FileSystemPathSemantics destinationSemantics,
        string destinationOwnershipBoundary,
        FileAction completedFileAction,
        string operationScope,
        Guid compatibilityBatchId,
        CompatibilityBatchManifest? compatibilityBatchManifest,
        bool forceCopyAndRetainSource,
        CancellationToken ct)
    {
        var hasSuccessfulAudioImport = results.Any(r => r.Success && !string.IsNullOrWhiteSpace(r.FinalPath) && !string.IsNullOrWhiteSpace(r.SourcePath) && FileUtils.IsAudioFile(r.SourcePath!));
        if (!hasSuccessfulAudioImport || string.IsNullOrWhiteSpace(audiobook.BasePath))
        {
            results.Add(ImportResult.Skipped(
                "No successful audio import in batch",
                file));
            logger.LogDebug("ImportFilesFromDirectory: Skipping companion file {File} because no successful audio import was recorded for the batch", file);
            return;
        }

        try
        {
            var companionPlaced = ImportCompanionDestinationResolver.TryResolveRelativeDestination(companionSourceRoots, file, audiobook.BasePath, results, fileSourceSemantics, destinationSemantics, out var relativePath);
            if (!companionPlaced || !destinationPlanner.TryResolve(audiobook.BasePath, relativePath, destinationSemantics, out var destination))
            {
                results.Add(companionPlaced ? ImportResult.ImportFailure(completedFileAction, file, audiobook.BasePath) : ImportResult.Skipped($"Companion file {Path.GetFileName(file)} has no destination inside the audiobook folder: it came from neither the batch's source directory nor an archive, and no audio file was imported from its own directory"));
                logger.LogWarning("Companion import not placed inside the audiobook base path. Audiobook {AudiobookId}, Source {Source}, Placed {Placed}, Relative {Relative}, BasePath {BasePath}", audiobook.Id, file, companionPlaced, relativePath, audiobook.BasePath);
                return;
            }

            var sourceProof =
                await ResolvePublishableSourceProofAsync(
                    file,
                    ct);
            if (!sourceProof.HasValue)
            {
                results.Add(ImportResult.ImportFailure(completedFileAction, file, destination));
                return;
            }
            var destinationReservation = await destinationPlanner.PlanIdempotentOrUniqueAsync(
                sourceProof.Value,
                destination,
                usedDestinations,
                destinationSemantics,
                ct);
            destination = destinationReservation.Path;
            var companionPublication =
                await PerformOwnedFileActionAsync(
                    completedFileAction,
                    file,
                    destination,
                    destinationOwnershipBoundary,
                    destinationSemantics,
                    FileMoveOperationIdentity.CreateForPaths(
                        operationScope,
                        audiobook.Id,
                        completedFileAction,
                        file,
                        fileSourceSemantics,
                        sourceProof.Value,
                        destination,
                        destinationSemantics),
                    sourceProof.Value,
                    audiobook.Id,
                    compatibilityBatchId,
                    compatibilityBatchManifest,
                    forceCopyAndRetainSource,
                    ct);
            if (companionPublication == null)
            {
                results.Add(ImportResult.ImportFailure(completedFileAction, file, destination));
                return;
            }

            ImportDestinationPlanner.Commit(destinationReservation, usedDestinations);
            results.Add(ImportResult.ImportSuccess(
                completedFileAction,
                companionPublication.EffectiveAction,
                companionPublication.SourceDisposition
                    == FilePublicationSourceDisposition.Retained
                        ? ImportSourceDisposition.Retained
                        : companionPublication.SourceDisposition
                            == FilePublicationSourceDisposition.Retired
                                ? ImportSourceDisposition.Retired
                                : ImportSourceDisposition.Unchanged,
                file,
                destination,
                warningCode: companionPublication.ReasonCode,
                message: companionPublication.Message));
        }
        catch (Exception exception) when (exception is not (OperationCanceledException or OutOfMemoryException or StackOverflowException))
        {
            results.Add(ImportResult.Exception(exception, file));
            logger.LogWarning(exception, $"Failed companion-file import {file}");
        }
    }
}
