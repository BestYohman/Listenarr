using Listenarr.Application.Common.Exceptions;
using Listenarr.Domain.Common;
using Microsoft.Extensions.Logging;

namespace Listenarr.Application.Downloads.Import;

public partial class DownloadImportService
{
    private static AudioQualityInput? ResolveBestExistingQuality(
        Audiobook audiobook,
        QualityProfile? profile)
    {
        AudioQualityInput? bestExisting = null;
        foreach (var file in audiobook.Files ?? [])
        {
            var input = ImportQualityEvaluator.FromFile(file);
            // An unknown bitrate may pass the import gate, but it cannot
            // displace a known bitrate when choosing the comparison point.
            if (bestExisting is { BitrateBitsPerSecond: > 0 }
                && input.BitrateBitsPerSecond is not > 0
                && !QualityMatcher.IsLossless(input)
                && !QualityMatcher.Match(input, profile).IsMatch)
            {
                continue;
            }

            if (bestExisting is null || ImportQualityEvaluator.IsAcceptable(input, bestExisting.Value, profile))
            {
                bestExisting = input;
            }
        }

        return bestExisting;
    }

    /// <summary>
    /// Number the files of an interrupted import as part of the whole release. Numbered by themselves,
    /// the last five of ten would become parts 1 to 5 again and play in the wrong order.
    /// </summary>
    private static List<PlannedImportFile> PlanWholeRelease(
        List<PlannedImportFile> remaining,
        IReadOnlyList<ImportSourceFile>? release,
        StringComparer comparer) =>
        release != null && remaining.All(file => release.Any(source => comparer.Equals(source.Path, file.FullPath)))
            ? MultiFileImportPlanner.BuildPlans(release.Select(source => (source.Path, (string?)null)), comparer)
            : remaining;

    /// <summary>
    /// Whether the files the book has are the ones this download already put there. Asked while the book is
    /// locked, because a scan, a manual import or another download can have supplied it since.
    /// </summary>
    private static bool IsFinishingFirstImport(Audiobook book, DownloadImportOptions? options)
    {
        if (options?.FirstImportFileCount is not > 0)
        {
            return false;
        }

        if (options.FirstImportSources is not { Count: > 0 } sources)
        {
            return true;
        }

        // Importing does not change a file, so one of another size is not from this download.
        var sizes = sources.Select(source => source.Length).ToHashSet();
        return (book.Files ?? []).All(file => file.Size is not > 0 || sizes.Contains(file.Size.Value));
    }

    private static ApplicationConflictException Stop(string code, string message) =>
        ReplacementEvaluator.Stop(code, message);

    private async Task<List<UpgradeFile>> InspectOriginalsAsync(Audiobook book, bool enabled, CancellationToken ct)
    {
        if (!enabled) throw Stop(ReplacementOutcome.Unavailable, "Metadata processing is switched off in settings, so a replacement cannot be checked.");
        var originals = new List<UpgradeFile>();
        foreach (var file in book.Files!)
        {
            if (string.IsNullOrEmpty(file.Path) || !FileUtils.IsAudioFile(file.Path))
                throw Stop(ReplacementOutcome.Unavailable, "The existing copy has a file that is not recognised as audio.");
            var owner = await audiobookFileService.CheckAudiobookFileOwnershipAsync(book, file.Path, cancellationToken: ct);
            if (owner.Outcome != AudiobookFileOwnershipCheckOutcome.AlreadyOwnedByAudiobook ||
                owner.ExistingFile?.Id != file.Id)
                throw Stop(ReplacementOutcome.Unavailable, "An existing file could not be confirmed as belonging only to this book.");
            var proof = await ResolvePublishableSourceProofAsync(file.Path, ct);
            var metadata = await metadataService.ExtractFileMetadataAsync(file.Path);
            if (!proof.HasValue || metadata == null)
                throw Stop(ReplacementOutcome.Retry, "An existing file is missing, locked or could not be read.");
            originals.Add(new(file.Path, file.Path, proof.Value, metadata));
        }
        return originals;
    }

    internal static bool IsCompleteUpgrade(AudioMetadata[] existing, AudioMetadata[] candidates, QualityProfile? profile,
        bool approved = false, ReplacementContext? context = null) =>
        ReplacementEvaluator.IsCompleteUpgrade(existing, candidates, profile, approved, context);

    private bool CanReplace(
        Audiobook book,
        List<UpgradeFile> originals,
        AudioMetadata?[] candidates,
        QualityProfile? profile,
        DownloadImportOptions? options,
        bool approved)
    {
        if (candidates.Length == 0 || candidates.Any(metadata => metadata == null))
            throw Stop(ReplacementOutcome.Retry, "A downloaded file could not be read.");
        if (!IsCompleteUpgrade([.. originals.Select(x => x.Metadata)], [.. candidates.OfType<AudioMetadata>()], profile, approved,
            new(book.Runtime is > 0 ? book.Runtime.Value * 60d : null, book.Authors, book.Narrators)))
            return false;
        if (options?.ProcessingJob == null || replacement == null)
            throw Stop(ReplacementOutcome.Unavailable, "A recoverable download job is required for release replacement.");
        return true;
    }

    private async Task<List<ImportResult>> ReplaceAsync(
        Audiobook audiobook,
        DownloadProcessingJob job,
        List<UpgradeFile> upgrades,
        List<UpgradeFile> originals,
        bool complete,
        FileAction requestedAction,
        CancellationToken ct)
    {
        if (!complete)
            throw Stop(ReplacementOutcome.Unavailable, "The new files could not all be placed beside the existing copy, which was kept.");
        await replacement!.ReplaceReleaseAsync(audiobook, job, upgrades, originals, ct);
        return [.. upgrades.Select(file => ImportResult.ImportSuccess(requestedAction,
            FileAction.Copy, ImportSourceDisposition.Retained, file.Source, file.Destination,
            true, message: "Release upgraded. Original audio retained for recovery."))];
    }

    private async Task<(List<string> Files, FileAction Action)> ExpandArchivesAsync(
        int audiobookId,
        List<string> files,
        ApplicationSettings settings,
        FileAction completedFileAction)
    {
        var archives = files
            .Where(archiveExtractor.IsArchive)
            .Where(file => !FileUtils.IsBlacklistedFile(file, settings.ImportBlacklistExtensions))
            .ToList();
        List<string> expanded = [.. files.Where(file => !archives.Contains(file))];
        expanded.AddRange(await archiveImportExtractor.ExtractAsync(archives));
        if (archives.Count > 0 && completedFileAction == FileAction.HardlinkCopy)
        {
            completedFileAction = FileAction.Copy;
            logger.LogWarning("Audiobook {AudiobookId} contains archives thus Hard link mode is impossible: Completed action switched to copy", audiobookId);
        }

        return (expanded, completedFileAction);
    }
}
