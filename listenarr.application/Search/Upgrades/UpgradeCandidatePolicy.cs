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

            var runtime = RuntimeSeconds(audiobook, files);
            foreach (var result in results)
            {
                result.Quality = ReleaseQualityEstimator.Estimate(result, runtime, audiobook.QualityProfile)
                    ?? result.Quality;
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
                .Select(file => QualityMatcher.Match(ImportQualityEvaluator.FromFile(file), profile))
                .Where(match => match.IsMatch)
                .Select(match => match.Rung!)
                .MinBy(rung => rung.Priority);

            // A failed download is the blocklist's business: it may have failed for a reason that
            // has since been fixed, and the entry can be removed.
            var tried = earlierDownloads
                .Where(download => download.Status != DownloadStatus.Failed)
                .Select(ReleaseIdentity.ForGrabbed)
                .OfType<string>()
                .ToHashSet(StringComparer.OrdinalIgnoreCase);

            var rejections = new List<UpgradeRejection>();
            var accepted = new List<(AutomaticCandidateScore Score, int Priority)>();
            foreach (var candidate in assessment.Candidates.Where(candidate => !candidate.IsRejected))
            {
                var release = candidate.SearchResult;
                var priority = QualityMatcher.PriorityOf(release.Quality, profile);
                var reason = priority is null
                    ? "Quality could not be worked out from the listing"
                    : existing != null && priority >= existing.Priority
                        ? $"'{release.Quality}' is not better than the existing '{existing.Quality}'"
                        : ReleaseIdentity.For(release) is { } identity && tried.Contains(identity)
                            ? "This release was already downloaded for this book"
                            : null;
                if (reason == null)
                {
                    accepted.Add((candidate, priority!.Value));
                }
                else
                {
                    rejections.Add(new(release.Title, reason));
                }
            }

            var best = accepted
                .OrderBy(candidate => candidate.Priority)
                .ThenByDescending(candidate => candidate.Score.TotalScore)
                .ThenBy(candidate => candidate.Score.SearchResult.IndexerId)
                .ThenBy(candidate => candidate.Score.SearchResult.Id, StringComparer.Ordinal)
                .Select(candidate => candidate.Score)
                .FirstOrDefault();
            return new(best, existing?.Quality, rejections);
        }

        private static double? RuntimeSeconds(Audiobook audiobook, IReadOnlyCollection<AudiobookFile> files)
        {
            double? listed = audiobook.Runtime is > 0 ? audiobook.Runtime.Value * 60d : null;
            if (files.Count == 0 || files.Any(file => file.DurationSeconds is not > 0))
            {
                return listed;
            }

            var measured = files.Sum(file => file.DurationSeconds!.Value);

            // Two copies left side by side by an older version would double the running time.
            return listed is { } expected && measured > expected * 1.5 ? expected : measured;
        }
    }
}
