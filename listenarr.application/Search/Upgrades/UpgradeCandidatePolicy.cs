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

using Listenarr.Application.Downloads.Import;
using Listenarr.Domain.Common;

namespace Listenarr.Application.Search.Upgrades
{
    public sealed record UpgradeRejection(string Title, string Reason);

    public sealed record UpgradeSelection(
        AutomaticCandidateScore? Best,
        string? ExistingQuality,
        IReadOnlyList<UpgradeRejection> Rejections);

    /// <summary>
    /// Chooses a replacement for a book that already has audio, following Sonarr and Radarr: each
    /// release is judged on its own (UpgradeDiskSpecification), a release already tried is not
    /// fetched again (AlreadyImportedSpecification), and quality outranks every other preference.
    /// </summary>
    public static class UpgradeCandidatePolicy
    {
        // Beyond this the copy on disk is incomplete, abridged, a different edition or there twice, and
        // sizes and running times can no longer be compared with it.
        private const double RunningTimeTolerance = 0.10;

        // Indexers round sizes, and a release can hold a cover besides the audio.
        private const double SameSizeTolerance = 0.005;

        private const string UnknownQuality = "Unknown";

        /// <summary>
        /// Why this book's copy should be left alone for now, or null when a better one may be looked
        /// for. Asked before searching, so books that cannot be upgraded cost no indexer requests.
        /// </summary>
        public static string? ReasonNotToUpgrade(
            Audiobook audiobook,
            IReadOnlyCollection<AudiobookFile> files,
            IReadOnlyCollection<Download> earlierDownloads)
        {
            ArgumentNullException.ThrowIfNull(audiobook);
            if (files.Count == 0)
            {
                return null;
            }

            if (audiobook.QualityProfile is not { UpgradeAllowed: true } profile)
            {
                return "Upgrades are switched off in its quality profile";
            }

            var copyArrived = files.Max(file => file.CreatedAt);
            if (earlierDownloads.Any(download => download.Status == DownloadStatus.ImportBlocked
                && (download.GetMetadataString(Download.ReplacementReviewMetadataKey) != null
                    || download.StartedAt > copyArrived)))
            {
                // Sonarr does the same: one held import stops further grabs, or every release would
                // be downloaded and held in turn.
                return "A downloaded copy is waiting for a decision in Activity";
            }

            var ranks = files.Select(file => QualityMatcher.RankForUpgrade(ImportQualityEvaluator.FromFile(file), profile)).ToList();
            if (ranks.Any(rank => rank.EffectiveKbps is null))
            {
                return "Its existing files have not been measured yet";
            }

            if (profile.Qualities is { Count: > 0 } && ranks.Any(rank => rank.Rung == null))
            {
                return "Its quality profile does not list the format of the existing copy";
            }

            return RunningTime(audiobook, files) is { Listed: { } listed, Measured: { } measured }
                && Math.Abs(measured - listed) > listed * RunningTimeTolerance
                    ? "The existing copy's running time does not match the book, so it may be incomplete or there twice"
                    : null;
        }

        /// <summary>
        /// Replace labels that are missing or contradicted by the release's size, so scoring,
        /// selection and the download record all see the same quality.
        /// </summary>
        public static void ApplyEstimatedQuality(
            IEnumerable<SearchResult> results,
            Audiobook audiobook,
            IReadOnlyCollection<AudiobookFile> files)
        {
            ArgumentNullException.ThrowIfNull(results);
            ArgumentNullException.ThrowIfNull(audiobook);

            var (listed, measured) = RunningTime(audiobook, files);
            foreach (var result in results)
            {
                var (label, ruledOut) = ReleaseQualityEstimator.Judge(result, measured ?? listed, audiobook.QualityProfile);
                result.Quality = label ?? (ruledOut ? UnknownQuality : result.Quality);
            }
        }

        public static UpgradeSelection Select(
            AutomaticSearchAssessment assessment,
            QualityProfile profile,
            IReadOnlyCollection<AudiobookFile> files,
            IReadOnlyCollection<Download> earlierDownloads)
        {
            ArgumentNullException.ThrowIfNull(assessment);

            var existing = files
                .Select(file => (File: file, Rank: QualityMatcher.RankForUpgrade(ImportQualityEvaluator.FromFile(file), profile)))
                .ToList();
            var timed = existing.All(file => file.File.DurationSeconds is > 0);
            List<(UpgradeRank Rank, double Seconds)> weighed =
                [.. existing.Select(file => (file.Rank, timed ? file.File.DurationSeconds!.Value : 1))];
            UpgradeRank? best = weighed.Where(file => file.Rank.Rung != null).ToList() is { Count: > 0 } placed
                ? QualityMatcher.TypicalRank(placed, Order, worst: false)
                : null;
            if (!profile.UpgradeAllowed || existing.Any(file => file.Rank.Rung == null || file.Rank.EffectiveKbps == null))
            {
                // Without knowing what is there, nothing can be shown to be better.
                return new(null, best?.Rung?.Quality, []);
            }

            var sound = existing.Count == 0 ? null : QualityMatcher.AverageKbps(weighed, owned: true);
            var tried = AlreadyTried(earlierDownloads);
            var rejections = new List<UpgradeRejection>();
            var accepted = new List<(AutomaticCandidateScore Score, int Priority)>();
            foreach (var candidate in assessment.Candidates.Where(IsEligible))
            {
                var release = candidate.SearchResult;
                var rank = QualityMatcher.RankLabelForUpgrade(release.Quality, profile);
                var reason = rank.Rung is not { Allowed: true }
                    ? "Quality could not be worked out from the listing"
                    : best is { } current && Order(rank) >= Order(current)
                        ? $"'{release.Quality}' is not better than the existing '{current.Rung!.Quality}'"
                        : best != null && !QualityMatcher.SoundsAtLeastAsGood(rank.EffectiveKbps, sound)
                            ? $"'{release.Quality}' would not sound as good as the existing copy"
                            : IsSameSize(release, files)
                                ? "It is as large as the existing copy, so these are most likely the same files"
                            : WasTried(release, tried)
                                ? "This release was already downloaded for this book"
                                : null;
                if (reason == null)
                {
                    accepted.Add((candidate, rank.Rung!.Priority));
                }
                else
                {
                    rejections.Add(new(release.Title, reason));
                }
            }

            var chosen = accepted
                .OrderBy(candidate => candidate.Priority)
                .ThenByDescending(candidate => candidate.Score.TotalScore)
                .ThenBy(candidate => candidate.Score.SearchResult.IndexerId)
                .ThenBy(candidate => candidate.Score.SearchResult.Id, StringComparer.Ordinal)
                .Select(candidate => candidate.Score)
                .FirstOrDefault();
            return new(chosen, best?.Rung?.Quality, rejections);
        }

        /// <summary>
        /// Leave out releases already downloaded for a book that still has no files. They could not be
        /// imported, and fetching the same one every day will not change that.
        /// </summary>
        public static List<SearchResult> ExcludeAlreadyTried(
            IReadOnlyCollection<SearchResult> results,
            IReadOnlyCollection<Download> earlierDownloads)
        {
            var tried = AlreadyTried(earlierDownloads.Where(download => download.Status == DownloadStatus.ImportBlocked));
            return tried.Count == 0 ? [.. results] : [.. results.Where(result => !WasTried(result, tried))];
        }

        // A failed download is the blocklist's business: it may have failed for a reason that has
        // since been fixed, and the entry can be removed.
        private static HashSet<string> AlreadyTried(IEnumerable<Download> downloads) => downloads
            .Where(download => download.Status != DownloadStatus.Failed)
            .Select(ReleaseIdentity.ForGrabbed)
            .OfType<string>()
            .ToHashSet(StringComparer.OrdinalIgnoreCase);

        /// <summary>
        /// Listings name a round bitrate, such as 64 kbps for files that average 54. The size gives away that such a release
        /// is the copy that is already there.
        /// </summary>
        private static bool IsSameSize(SearchResult release, IReadOnlyCollection<AudiobookFile> files)
        {
            if (files.Count == 0 || files.Any(file => file.Size is not > 0))
            {
                return false;
            }

            var owned = files.Sum(file => file.Size!.Value);
            return Math.Abs(release.Size - owned) <= owned * SameSizeTolerance;
        }

        private static bool WasTried(SearchResult release, HashSet<string> tried) =>
            ReleaseIdentity.For(release) is { } identity && tried.Contains(identity);

        // The score takes points off for age and for a modest bitrate, so a good old torrent can end
        // up at zero. Quality is compared properly here, so that alone is not a reason to drop one.
        internal static bool IsEligible(AutomaticCandidateScore candidate) =>
            candidate.Identity.IsConfirmed
            && candidate.Compatibility.IsCompatible
            && candidate.SourceIsCurrent
            && candidate.Quality.RejectionReasons.All(reason => reason == SearchResultScorer.NoScoreLeft);

        private static int Order(UpgradeRank rank) => rank.BelowLowestRung ? int.MaxValue : rank.Rung!.Priority;

        private static (double? Listed, double? Measured) RunningTime(Audiobook audiobook, IReadOnlyCollection<AudiobookFile> files)
        {
            double? listed = audiobook.Runtime is > 0 ? audiobook.Runtime.Value * 60d : null;
            return files.Count == 0 || files.Any(file => file.DurationSeconds is not > 0)
                ? (listed, null)
                : (listed, files.Sum(file => file.DurationSeconds!.Value));
        }
    }
}
