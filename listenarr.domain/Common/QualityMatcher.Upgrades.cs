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
namespace Listenarr.Domain.Common
{
    /// <summary>Where one audio file stands when deciding whether another copy should replace it.</summary>
    /// <param name="Rung">The profile rung the file sits on, whether or not that rung is ticked.</param>
    /// <param name="EffectiveKbps">Bitrate adjusted for codec, or null when it was never measured.</param>
    /// <param name="IsLossless">The file keeps everything the recording has.</param>
    /// <param name="BelowLowestRung">The file is worse than the lowest rung for its codec.</param>
    public readonly record struct UpgradeRank(
        QualityDefinition? Rung,
        double? EffectiveKbps,
        bool IsLossless,
        bool BelowLowestRung);

    /// <summary>
    /// Comparing two copies of a book. The profile's order says which quality is preferred, but that
    /// order can put a small M4B above a large MP3, so a replacement must also not sound worse.
    /// </summary>
    public static partial class QualityMatcher
    {
        // Bitrates are only comparable across codecs after allowing for how well each one compresses.
        private const double AacEfficiency = 1.3;
        private const double OpusEfficiency = 1.6;
        private const double VorbisEfficiency = 1.15;

        // Absorbs encoder variance between two copies of the same nominal quality.
        private const double SoundTolerance = 0.95;

        // How much of a copy's running time may be an intro or credits of another quality.
        public const double OddFileShare = 0.02;

        /// <summary>
        /// Place a file on the profile's ladder by what it is, not by what is ticked. Unticking a
        /// quality means "do not fetch this", not "the copy I own is worthless".
        /// </summary>
        public static UpgradeRank RankForUpgrade(AudioQualityInput file, QualityProfile? profile)
        {
            var kbps = NormalizeKbps(file.BitrateBitsPerSecond);
            var lossless = IsLosslessFile(file);
            double? effective = lossless ? double.PositiveInfinity : kbps * Efficiency(file);
            if (profile?.Qualities is not { Count: > 0 } qualities)
            {
                return new UpgradeRank(null, effective, lossless, false);
            }

            var ticked = new QualityProfile
            {
                Name = profile.Name,
                Qualities = [.. qualities.Select(rung => new QualityDefinition
                {
                    Quality = rung.Quality,
                    Allowed = true,
                    Priority = rung.Priority,
                    Codec = rung.Codec,
                    Bitrate = rung.Bitrate,
                    IsLossless = rung.IsLossless
                })]
            };
            var match = Match(file, ticked);
            if (!match.IsMatch)
            {
                return new UpgradeRank(null, effective, lossless, false);
            }

            var info = EffectiveRung(match.Rung!);
            var below = !lossless && kbps is int actual && info.BitrateKbps is int nominal && !MeetsRung(actual, nominal);
            var original = qualities.First(rung => rung.Priority == match.Rung!.Priority && rung.Quality == match.Rung.Quality);
            return new UpgradeRank(original, effective, lossless, below);
        }

        /// <summary>The same placement for a quality known only by its profile label.</summary>
        public static UpgradeRank RankLabelForUpgrade(string? label, QualityProfile? profile)
        {
            var rung = profile?.Qualities?.FirstOrDefault(quality =>
                string.Equals(quality.Quality, label, StringComparison.OrdinalIgnoreCase));
            return rung == null ? default : new UpgradeRank(rung, EffectiveKbps(rung), EffectiveRung(rung).IsLossless, false);
        }

        /// <summary>Whether a copy would sound at least as good as another, whatever the profile prefers.</summary>
        public static bool SoundsAtLeastAsGood(double? candidateKbps, double? existingKbps) =>
            candidateKbps is { } candidate && existingKbps is { } existing
            && (double.IsPositiveInfinity(candidate)
                || (!double.IsPositiveInfinity(existing) && candidate >= existing * SoundTolerance));

        /// <summary>
        /// The worst (or best) place on the ladder that a copy holds for more than a moment. A short
        /// credits track at another bitrate does not decide for a whole book.
        /// </summary>
        public static UpgradeRank TypicalRank(
            IEnumerable<(UpgradeRank Rank, double Seconds)> files,
            Func<UpgradeRank, int> order,
            bool worst)
        {
            var sorted = files.OrderBy(file => worst ? -(long)order(file.Rank) : order(file.Rank)).ToList();
            var allowance = sorted.Sum(file => file.Seconds) * OddFileShare;
            return sorted.SkipWhile(file => (allowance -= file.Seconds) > 0).First().Rank;
        }

        /// <summary>How a whole copy sounds, by running time, or null when part of it was never measured.</summary>
        /// <param name="files"></param>
        /// <param name="owned">
        /// Whether this is the copy that would be replaced. One with mostly lossless files is worth
        /// keeping even if its intro is not; in a new copy, the lossy part is what would be noticed.
        /// </param>
        public static double? AverageKbps(IReadOnlyCollection<(UpgradeRank Rank, double Seconds)> files, bool owned)
        {
            if (files.Any(file => file.Rank.EffectiveKbps is null))
            {
                return null;
            }

            var lossy = files.Where(file => !file.Rank.IsLossless).ToList();
            var seconds = lossy.Sum(file => file.Seconds);
            return lossy.Count == 0 || owned && seconds < files.Sum(file => file.Seconds) / 2
                ? double.PositiveInfinity
                : lossy.Sum(file => file.Rank.EffectiveKbps!.Value * file.Seconds) / seconds;
        }

        /// <summary>
        /// How a rung sounds relative to the others, for putting a ladder in quality order. A variable
        /// bitrate rung has no stated figure; MP3 VBR audiobooks usually land a little above 192.
        /// </summary>
        public static double EffectiveKbps(QualityDefinition rung)
        {
            ArgumentNullException.ThrowIfNull(rung);
            var info = EffectiveRung(rung);
            return info.IsLossless
                ? double.PositiveInfinity
                : (info.BitrateKbps ?? 200) * EfficiencyOf(info.Codec);
        }

        private static double Efficiency(AudioQualityInput file)
        {
            // The stream's own codec wins: an M4B container says AAC even when the codec says otherwise.
            var codec = string.IsNullOrWhiteSpace(file.Codec) ? null : CanonicalCodec(file.Codec);
            if (codec is "AAC" or "MP3" or "OPUS" or "OGG Vorbis")
            {
                return EfficiencyOf(codec);
            }

            var groups = MapCodec(file);
            return EfficiencyOf(groups.Contains("OPUS") ? "OPUS"
                : groups.Contains("AAC") ? "AAC"
                : groups.Contains("OGG Vorbis") ? "OGG Vorbis"
                : null);
        }

        private static double EfficiencyOf(string? codec) => codec switch
        {
            "AAC" => AacEfficiency,
            "OPUS" => OpusEfficiency,
            "OGG Vorbis" => VorbisEfficiency,
            _ => 1
        };
    }
}
