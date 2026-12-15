using System.Globalization;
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

    private static ApplicationConflictException Review(string message) =>
        new("replacement_review", message);

    private async Task<List<UpgradeFile>> InspectOriginalsAsync(Audiobook book, bool enabled, CancellationToken ct)
    {
        if (!enabled) throw Review("Metadata processing is required to verify a replacement.");
        var originals = new List<UpgradeFile>();
        foreach (var file in book.Files!)
        {
            if (string.IsNullOrEmpty(file.Path) || !FileUtils.IsAudioFile(file.Path))
                throw Review("Cannot identify original audio.");
            var owner = await audiobookFileService.CheckAudiobookFileOwnershipAsync(book, file.Path, cancellationToken: ct);
            if (owner.Outcome != AudiobookFileOwnershipCheckOutcome.AlreadyOwnedByAudiobook ||
                owner.ExistingFile?.Id != file.Id)
                throw Review("Cannot establish exclusive ownership of original audio.");
            var proof = await ResolvePublishableSourceProofAsync(file.Path, ct);
            var metadata = await metadataService.ExtractFileMetadataAsync(file.Path);
            if (!proof.HasValue || metadata == null)
                throw Review("Cannot verify original audio.");
            originals.Add(new(file.Path, file.Path, proof.Value, metadata));
        }
        return originals;
    }

    internal static bool IsCompleteUpgrade(AudioMetadata[] existing, AudioMetadata[] candidates, QualityProfile? profile,
        bool approved = false)
    {
        if (approved && existing.Length > 0 && candidates.Length > 0 && candidates.All(m => m.HasAudioStream))
        {
            return true;
        }

        if (existing.Length == 0 || candidates.Length == 0 ||
            existing.Concat(candidates).Any(m => !m.HasAudioStream || m.Duration <= TimeSpan.Zero ||
                string.IsNullOrWhiteSpace(m.Codec)))
            throw Review("Audio stream, codec or duration could not be verified.");

        int Rank(AudioMetadata m)
        {
            var input = ImportQualityEvaluator.FromMetadata(m, string.Empty);
            if (!QualityMatcher.IsLossless(input) && m.BitRate is not > 0)
                throw Review("Unknown lossy bitrate.");
            if (profile?.Qualities is { Count: > 0 })
            {
                var match = QualityMatcher.Match(input, profile);
                if (match.IsMatch) return match.Rung!.Priority;
                if (match.Kind == QualityMatchKind.NoBitrateRung) return int.MaxValue;
                throw Review("Quality cannot be ranked by this profile.");
            }
            return QualityMatcher.IsLossless(input) ? int.MinValue : -m.BitRate!.Value;
        }

        if (profile?.Qualities is { Count: > 0 } && profile.Qualities.All(q => !q.Allowed)) return false;
        if (candidates.Max(Rank) >= existing.Min(Rank)) return false;

        if (NarratorsConflict(existing, candidates))
            throw Review("The new copy appears to have a different narrator.");

        // Running time is what shows a missing chapter, an abridged edition or a different recording.
        // Tags and track numbers do not: good copies often disagree on an album name or number every
        // file 1. Retail intros and encoder padding explain small differences, so those are allowed.
        var before = existing.Sum(m => m.Duration.TotalSeconds);
        var after = candidates.Sum(m => m.Duration.TotalSeconds);
        if (before - after > Math.Max(90, before * 0.01))
            throw Review($"The new copy is {Minutes(before - after)} shorter than the existing one.");
        if (after - before > Math.Max(180, before * 0.03))
            throw Review($"The new copy is {Minutes(after - before)} longer than the existing one.");
        return true;
    }

    private static string Minutes(double seconds) =>
        string.Create(CultureInfo.InvariantCulture, $"{seconds / 60:0.#} minutes");

    private static bool NarratorsConflict(AudioMetadata[] existing, AudioMetadata[] candidates)
    {
        static HashSet<string> Names(IEnumerable<AudioMetadata> files) => files
            .SelectMany(m => (m.Narrator ?? string.Empty).Split(
                [' ', ',', ';', '/', '&', '.'], StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
            .Where(word => word.Length > 2)
            .ToHashSet(StringComparer.OrdinalIgnoreCase);

        var before = Names(existing);
        var after = Names(candidates);
        return before.Count > 0 && after.Count > 0 && !before.Overlaps(after);
    }

    private bool CanReplace(
        List<UpgradeFile> originals,
        AudioMetadata?[] candidates,
        QualityProfile? profile,
        DownloadImportOptions? options,
        bool approved)
    {
        if (candidates.Length == 0 || candidates.Any(metadata => metadata == null))
            throw Review("Cannot verify incoming audio.");
        if (!IsCompleteUpgrade([.. originals.Select(x => x.Metadata)], [.. candidates.OfType<AudioMetadata>()], profile, approved))
            return false;
        if (options?.ProcessingJob == null || replacement == null)
            throw Review("A recoverable download job is required for release replacement.");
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
            throw Review("Incomplete release plan. Existing files retained.");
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
