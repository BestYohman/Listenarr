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
using System.Text.RegularExpressions;
using Listenarr.Domain.Common;

namespace Listenarr.Application.Search.Upgrades
{
    /// <summary>
    /// Works out which rung of a quality profile a listing belongs on when its own label cannot be
    /// taken at face value. Many audiobook listings give no bitrate, and some claim one the files
    /// cannot have. Size divided by running time settles both.
    /// </summary>
    public static partial class ReleaseQualityEstimator
    {
        private const double MinimumRuntimeSeconds = 600;
        private const double MinimumPlausibleKbps = 16;
        private const double MaximumPlausibleKbps = 500;

        // A listing's size is not all audio. Usenet posts carry recovery files and encoding
        // overhead; torrents usually carry only a cover and text files. Landing on a rung allows a few
        // percent either way, so these are typical figures and not worst cases.
        private const double UsenetAudioShare = 0.93;
        private const double TorrentAudioShare = 1.0;

        // A claim is believed unless the size falls well short of it.
        private const double ClaimTolerance = 0.70;

        /// <summary>
        /// The allowed profile rung the release most likely belongs on, or null when nothing
        /// reliable can be said about it.
        /// </summary>
        public static string? Estimate(SearchResult result, double? runtimeSeconds, QualityProfile? profile) =>
            Judge(result, runtimeSeconds, profile).Label;

        /// <summary>
        /// The same estimate, saying apart "nothing to go on" from "the size rules the claim out". The
        /// second must not fall back to the listing's own label, which is the thing being doubted.
        /// </summary>
        public static (string? Label, bool RuledOut) Judge(
            SearchResult result,
            double? runtimeSeconds,
            QualityProfile? profile)
        {
            ArgumentNullException.ThrowIfNull(result);

            var estimated = AudioKbps(result, runtimeSeconds);
            if (estimated < MinimumPlausibleKbps)
            {
                // Far too small to be the whole book: a sample, one chapter or an ebook.
                return (null, true);
            }

            var codec = CodecOf(result);
            double? kbps = null;
            if (codec != "flac")
            {
                var stated = StatedKbps(result);
                var plausible = estimated is <= MaximumPlausibleKbps ? estimated : null;
                kbps = stated is { } claim && !(plausible < claim * ClaimTolerance) ? claim : plausible;
                if (kbps is null)
                {
                    return (null, false);
                }
            }

            var rank = QualityMatcher.RankForUpgrade(
                new AudioQualityInput
                {
                    Codec = codec,
                    Format = codec,
                    BitrateBitsPerSecond = kbps is { } value ? (int)(value * 1000) : null
                },
                profile);
            return rank.Rung is { Allowed: true } rung && !rank.BelowLowestRung
                ? (rung.Quality, false)
                : (null, true);
        }

        private static double? AudioKbps(SearchResult result, double? runtimeSeconds)
        {
            if (result.Size <= 0 || runtimeSeconds is not >= MinimumRuntimeSeconds)
            {
                return null;
            }

            var usenet = !string.IsNullOrWhiteSpace(result.NzbUrl)
                || string.Equals(result.DownloadType, "Usenet", StringComparison.OrdinalIgnoreCase);
            return result.Size * 8d / 1000d / runtimeSeconds.Value
                * (usenet ? UsenetAudioShare : TorrentAudioShare);
        }

        private static string CodecOf(SearchResult result)
        {
            // The title and declared format outrank the label: parsers write "MP3 128kbps" for any
            // listing that mentions 128, including an M4B.
            var described = $"{result.Title} {result.Format}";
            return CodecIn(described) ?? CodecIn(result.Quality) ?? "mp3";
        }

        private static string? CodecIn(string? text)
        {
            if (string.IsNullOrWhiteSpace(text))
            {
                return null;
            }

            if (Mentions(text, "flac") || Mentions(text, "alac")) return "flac";
            if (Mentions(text, "m4b") || Mentions(text, "m4a") || Mentions(text, "aac")) return "aac";
            if (Mentions(text, "mp3")) return "mp3";
            if (Mentions(text, "opus")) return "opus";
            return Mentions(text, "vorbis") || Mentions(text, "ogg") ? "vorbis" : null;
        }

        private static bool Mentions(string text, string token) =>
            Regex.IsMatch(text, $@"(?<![a-z0-9]){token}(?![a-z])", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

        private static double? StatedKbps(SearchResult result)
        {
            var fromTitle = TitleBitrate().Match(result.Title ?? string.Empty);
            var text = fromTitle.Success
                ? fromTitle.Groups[1].Value
                : LabelBitrate().Match(result.Quality ?? string.Empty).Groups[1].Value;
            return double.TryParse(text, NumberStyles.None, CultureInfo.InvariantCulture, out var kbps)
                && kbps is >= MinimumPlausibleKbps and <= MaximumPlausibleKbps
                    ? kbps
                    : null;
        }

        [GeneratedRegex(@"(?<!\d)(\d{2,3})\s*(?:k|kb|kbps|kbit|kbits|kb/s|kbit/s)(?![a-z0-9])", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
        private static partial Regex TitleBitrate();

        [GeneratedRegex(@"(?<!\d)(\d{2,3})(?!\d)", RegexOptions.CultureInvariant)]
        private static partial Regex LabelBitrate();
    }
}
