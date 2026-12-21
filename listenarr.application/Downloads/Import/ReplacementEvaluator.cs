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
using System.Globalization;
using System.Text;
using Listenarr.Application.Common.Exceptions;
using Listenarr.Domain.Common;

namespace Listenarr.Application.Downloads.Import;

/// <summary>Why a replacement did not go ahead. The code decides who is at fault and what happens next.</summary>
public static class ReplacementOutcome
{
    /// <summary>The release itself looks wrong. It is blocklisted, and can be approved by hand.</summary>
    public const string Review = "replacement_review";

    /// <summary>The copy already owned cannot be compared. Nothing is blocklisted; it can be approved by hand.</summary>
    public const string Hold = "replacement_hold";

    /// <summary>A setting or record stands in the way, so approving it would not help.</summary>
    public const string Unavailable = "replacement_unavailable";

    /// <summary>A locked file, a sleeping drive or a busy probe. Tried again shortly.</summary>
    public const string Retry = "replacement_retry";

    public static bool CanBeApproved(string code) => code is Review or Hold;
}

/// <summary>What is known about the book, beyond the files themselves.</summary>
public sealed record ReplacementContext(
    double? ListedSeconds = null,
    IReadOnlyCollection<string>? Authors = null,
    IReadOnlyCollection<string>? Narrators = null);

/// <summary>Decides whether a downloaded release is a complete and better copy of the book it would replace.</summary>
internal static class ReplacementEvaluator
{
    // A missing chapter is minutes long whatever the length of the book, so the shortfall allowed
    // does not grow with it. Extra time is retail intros and padding, which cannot lose anything.
    private const double MinimumShortfallSeconds = 90;
    private const double MaximumShortfallSeconds = 180;
    private const double MinimumExcessSeconds = 180;
    private const double MaximumExcessSeconds = 900;

    // How far a copy may sit from the published running time before it stops being a fair comparison.
    private const double ListedTolerance = 0.10;

    private static readonly HashSet<string> NarratorNoise = new(StringComparer.OrdinalIgnoreCase)
    {
        "and", "by", "cast", "full", "narrated", "narrator", "read", "the", "with",
        "artists", "author", "ensemble", "multiple", "narrators", "reader", "readers", "unknown", "various",
        "jr", "sr", "ii", "iii", "phd", "md"
    };

    public static ApplicationConflictException Stop(string code, string message) => new(code, message);

    public static bool IsCompleteUpgrade(
        IReadOnlyList<AudioMetadata> existing,
        IReadOnlyList<AudioMetadata> candidates,
        QualityProfile? profile,
        bool approved,
        ReplacementContext? context = null)
    {
        if (approved && existing.Count > 0 && candidates.Count > 0 && candidates.All(file => file.HasAudioStream))
        {
            return true;
        }

        if (existing.Count == 0 || candidates.Count == 0
            || existing.Concat(candidates).Any(file => !file.HasAudioStream || file.Duration <= TimeSpan.Zero
                || string.IsNullOrWhiteSpace(file.Codec)))
        {
            throw Stop(ReplacementOutcome.Retry, "Audio stream, codec or duration could not be verified.");
        }

        if (existing.Concat(candidates).Any(file =>
            !QualityMatcher.IsLossless(ImportQualityEvaluator.FromMetadata(file, string.Empty)) && file.BitRate is not > 0))
        {
            throw Stop(ReplacementOutcome.Hold, "The bitrate of at least one file is unknown.");
        }

        if (!IsBetter(existing, candidates, profile))
        {
            return false;
        }

        CompareNarrators(existing, candidates, context);

        CompareRunningTime(existing, candidates, context?.ListedSeconds);

        if (FirstMissingTrack(candidates) is { } track)
        {
            throw Stop(ReplacementOutcome.Review, $"Track {track} appears to be missing from the new copy.");
        }

        return true;
    }

    private static bool IsBetter(
        IReadOnlyList<AudioMetadata> existing,
        IReadOnlyList<AudioMetadata> candidates,
        QualityProfile? profile)
    {
        var ranked = profile?.Qualities is { Count: > 0 };
        if (ranked && profile!.Qualities.All(quality => !quality.Allowed))
        {
            return false;
        }

        var before = existing.Select(file => (File: file, Rank: RankOf(file, profile))).ToList();
        var after = candidates.Select(file => (File: file, Rank: RankOf(file, profile))).ToList();
        if (ranked)
        {
            if (before.Any(file => file.Rank.Rung == null))
            {
                throw Stop(ReplacementOutcome.Hold,
                    "This profile does not list the format of your existing copy, so the two cannot be ranked.");
            }

            if (after.Any(file => file.Rank.Rung == null))
            {
                throw Stop(ReplacementOutcome.Review, "The format of the new copy is not in this profile.");
            }

            if (after.Where(file => !file.Rank.Rung!.Allowed).Sum(file => Timed(file).Seconds)
                > after.Sum(file => Timed(file).Seconds) * QualityMatcher.OddFileShare)
            {
                return false;
            }
        }

        // The worst of the new copy must beat the best of the old one.
        var worstAfter = QualityMatcher.TypicalRank(after.Select(Timed), rank => Order(rank, ranked), worst: true);
        var bestBefore = QualityMatcher.TypicalRank(before.Select(Timed), rank => Order(rank, ranked), worst: false);
        return !(ranked && worstAfter.BelowLowestRung)
            && Order(worstAfter, ranked) < Order(bestBefore, ranked)
            && QualityMatcher.SoundsAtLeastAsGood(
                QualityMatcher.AverageKbps([.. after.Select(Timed)], owned: false),
                QualityMatcher.AverageKbps([.. before.Select(Timed)], owned: true));
    }

    private static (UpgradeRank Rank, double Seconds) Timed((AudioMetadata File, UpgradeRank Rank) file) =>
        (file.Rank, file.File.Duration.TotalSeconds);

    private static UpgradeRank RankOf(AudioMetadata file, QualityProfile? profile) =>
        QualityMatcher.RankForUpgrade(ImportQualityEvaluator.FromMetadata(file, string.Empty), profile);

    private static int Order(UpgradeRank rank, bool ranked)
    {
        if (ranked)
        {
            return rank.BelowLowestRung ? int.MaxValue : rank.Rung!.Priority;
        }

        return rank.IsLossless ? int.MinValue : -(int)rank.EffectiveKbps!.Value;
    }

    private static void CompareRunningTime(
        IReadOnlyList<AudioMetadata> existing,
        IReadOnlyList<AudioMetadata> candidates,
        double? listed)
    {
        var before = existing.Sum(file => file.Duration.TotalSeconds);
        var after = candidates.Sum(file => file.Duration.TotalSeconds);
        var shorter = before - after > Math.Clamp(before * 0.01, MinimumShortfallSeconds, MaximumShortfallSeconds);
        var longer = after - before > Math.Clamp(before * 0.03, MinimumExcessSeconds, MaximumExcessSeconds);
        if (!shorter && !longer)
        {
            return;
        }

        // When the new copy runs as long as the book should and the old one does not, the old one is
        // incomplete, abridged or there twice. That is not the release's fault.
        if (listed is > 0
            && Math.Abs(before - listed.Value) > listed.Value * ListedTolerance
            && Math.Abs(after - listed.Value) <= listed.Value * ListedTolerance)
        {
            throw Stop(ReplacementOutcome.Hold,
                $"Your existing copy runs {Length(before)}, but this book should run about {Length(listed.Value)}. The new copy runs {Length(after)}.");
        }

        // Discs announce themselves and retail copies do not, which adds up without anything missing. Or the
        // existing copy is the one that is short. Neither is certain enough to rule the release out.
        var uncertain = shorter && before - after <= before * 0.01
            || listed is > 0 && Math.Abs(after - listed.Value) * 2 < Math.Abs(before - listed.Value);
        throw Stop(uncertain ? ReplacementOutcome.Hold : ReplacementOutcome.Review,
            $"The new copy is {Length(Math.Abs(before - after))} {(shorter ? "shorter" : "longer")} than the existing one ({Length(after)} instead of {Length(before)}).");
    }

    private static string Length(double seconds) => seconds < 5400
        ? string.Create(CultureInfo.InvariantCulture, $"{seconds / 60:0.#} minutes")
        : string.Create(CultureInfo.InvariantCulture, $"{seconds / 3600:0.0} hours");

    /// <summary>
    /// The first gap in the track numbers, or null when they are complete or cannot be relied on.
    /// Plenty of good copies number every file 1 or not at all, so only a clean sequence is judged, and
    /// one that starts late may simply be a later volume. The running time would show a missing start.
    /// </summary>
    internal static int? FirstMissingTrack(IReadOnlyList<AudioMetadata> files)
    {
        if (files.Count < 2 || files.Any(file => file.TrackNumber is not >= 0))
        {
            return null;
        }

        if (files.Select(file => file.TrackNumber!.Value).Distinct().Count() == files.Count)
        {
            return Gap(files);
        }

        var discs = files.GroupBy(file => file.DiscNumber ?? 0).ToList();
        return discs.Any(disc => disc.Select(file => file.TrackNumber).Distinct().Count() != disc.Count())
            ? null
            : discs.OrderBy(disc => disc.Key).Select(disc => Gap([.. disc])).FirstOrDefault(gap => gap != null);

        static int? Gap(IReadOnlyList<AudioMetadata> sequence)
        {
            var numbers = sequence.Select(file => file.TrackNumber!.Value).ToHashSet();
            var totals = sequence.Select(file => file.TrackTotal ?? 0).Distinct().ToList();
            var total = totals.Count == 1 ? totals[0] : 0;
            var first = numbers.Min();
            // Counted from zero, the last of ten tracks is number nine.
            var last = Math.Max(numbers.Max(), first == 0 ? total - 1 : total);
            for (var number = first; number <= last; number++)
            {
                if (!numbers.Contains(number))
                {
                    return number;
                }
            }

            return null;
        }
    }

    /// <summary>
    /// Stop when both copies name a narrator and the names are different people. One shared first name is
    /// not enough, or Michael Kramer would pass for Michael Page.
    /// </summary>
    private static void CompareNarrators(
        IReadOnlyList<AudioMetadata> existing,
        IReadOnlyList<AudioMetadata> candidates,
        ReplacementContext? context)
    {
        var writers = People(context?.Authors ?? []).SelectMany(words => words).ToHashSet(StringComparer.Ordinal);
        // The tag that holds the narrator sometimes holds the author instead, which says nothing.
        var after = Without(People(candidates.Select(file => file.Narrator)), writers);
        var before = Without(People(existing.Select(file => file.Narrator)), writers);
        if (after.Count == 0)
        {
            return;
        }

        if (before.Count > 0)
        {
            if (AreDifferent(before, after))
            {
                throw Stop(
                    ReplacementOutcome.Review,
                    $"The new copy appears to have a different narrator: it names {Named(candidates.Select(file => file.Narrator))}, the copy you have names {Named(existing.Select(file => file.Narrator))}.");
            }
        }
        else if (People(context?.Narrators ?? []) is { Count: > 0 } listed && AreDifferent(listed, after))
        {
            // Only the catalogue says who reads the copy on disk, so this is worth asking about, no more.
            throw Stop(
                ReplacementOutcome.Hold,
                $"The new copy names a different narrator from the one listed for this book: it names {Named(candidates.Select(file => file.Narrator))}, the book lists {Named(context!.Narrators!)}.");
        }
    }

    /// <summary>The names as they are written, so whoever reads the message can tell a wrong tag from another reading.</summary>
    private static string Named(IEnumerable<string?> names)
    {
        var distinct = names
            .Where(name => !string.IsNullOrWhiteSpace(name))
            .Select(name => name!.Trim())
            .Distinct(StringComparer.OrdinalIgnoreCase)
            .Take(3)
            .Select(name => name.Length > 80 ? $"{name[..80]}..." : name)
            .ToList();
        return distinct.Count == 0 ? "no narrator" : string.Join(" and ", distinct.Select(name => $"\"{name}\""));
    }

    private static bool AreDifferent(List<string[]> before, List<string[]> after)
    {
        var old = before.SelectMany(words => words).ToHashSet(StringComparer.Ordinal);
        var next = after.SelectMany(words => words).ToHashSet(StringComparer.Ordinal);
        var shared = old.Intersect(next).Count();
        // Bill and William are the same man when the surname agrees.
        return shared < Math.Min(2, Math.Min(old.Count, next.Count))
            && !before.Select(words => words[^1]).Intersect(after.Select(words => words[^1])).Any();
    }

    private static List<string[]> Without(List<string[]> people, HashSet<string> words) =>
        [.. people.Select(person => person.Where(word => !words.Contains(word)).ToArray()).Where(person => person.Length > 0)];

    private static List<string[]> People(IEnumerable<string?> names) =>
    [
        .. names
            .SelectMany(name => Plain(name).Split([',', ';', '/', '&', '(', ')'], StringSplitOptions.RemoveEmptyEntries))
            .Select(person => person
                .Split([' ', '.', '-'], StringSplitOptions.RemoveEmptyEntries)
                .Where(word => word.Length > 1 && !NarratorNoise.Contains(word))
                .ToArray())
            .Where(person => person.Length > 0)
    ];

    // José and Jose are one person.
    private static string Plain(string? name) => new([.. (name ?? string.Empty)
        .Normalize(NormalizationForm.FormD)
        .Where(letter => CharUnicodeInfo.GetUnicodeCategory(letter) != UnicodeCategory.NonSpacingMark)
        .Select(char.ToLowerInvariant)]);
}
