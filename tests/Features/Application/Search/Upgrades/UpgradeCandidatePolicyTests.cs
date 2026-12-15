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

using Listenarr.Application.Search.Upgrades;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Application.Search.Upgrades
{
    [Trait("Name", nameof(UpgradeCandidatePolicyTests))]
    [Trait("Category", "Search")]
    public sealed class UpgradeCandidatePolicyTests : BaseTests
    {
        private const double TenHours = 36000;

        [Theory]
        [InlineData("Author - Book M4B", null, 64, "AAC 64kbps")]
        [InlineData("Author - Book M4B", "M4B", 128, "AAC 128kbps")]
        [InlineData("Author - Book", "Unknown", 128, "MP3 128kbps")]
        [InlineData("Author - Book MP3 320kbps", "MP3 320kbps", 320, "MP3 320kbps")]
        [InlineData("Author - Book M4B 128kbps", "MP3 128kbps", 128, "AAC 128kbps")]
        public void Estimate_PlacesTheReleaseOnTheRightRung(string title, string? label, int actualKbps, string expected)
        {
            Assert.Equal(expected, ReleaseQualityEstimator.Estimate(Torrent(title, label, actualKbps), TenHours, Profile()));
        }

        [Fact]
        public void Estimate_DoesNotBelieveABitrateTheSizeRulesOut()
        {
            var overstated = Torrent("Author - Book MP3 320kbps", "MP3 320kbps", 64);

            Assert.Equal("MP3 64kbps", ReleaseQualityEstimator.Estimate(overstated, TenHours, Profile()));
        }

        [Fact]
        public void Estimate_AllowsForUsenetRecoveryFiles()
        {
            // A 64 kbps book posted with about 10% of recovery files must not look better than 64.
            var post = Torrent("Author - Book MP3", "MP3", 70);
            post.NzbUrl = "https://indexer.test/1";
            post.TorrentUrl = string.Empty;

            Assert.Equal("MP3 64kbps", ReleaseQualityEstimator.Estimate(post, TenHours, Profile()));
        }

        [Fact]
        public void Estimate_SaysNothingWithoutABitrateOrRunningTime()
        {
            Assert.Null(ReleaseQualityEstimator.Estimate(Torrent("Author - Book M4B", "M4B", 128), null, Profile()));
            Assert.Null(ReleaseQualityEstimator.Estimate(Torrent("Author - Book", "Unknown", 5), TenHours, Profile()));
        }

        [Fact]
        public void Select_TakesTheBestQualityRatherThanTheHighestScore()
        {
            var popular = Candidate("Popular 128", "MP3 128kbps", score: 95);
            var better = Candidate("Quiet 320", "MP3 320kbps", score: 40);

            var selection = Select([popular, better], existingKbps: 64);

            Assert.Same(better, selection.Best);
            Assert.Equal("MP3 64kbps", selection.ExistingQuality);
        }

        [Fact]
        public void Select_LooksPastATopResultThatIsNotAnUpgrade()
        {
            var same = Candidate("Same 128", "MP3 128kbps", score: 99);
            var unknown = Candidate("No quality", "Unknown", score: 98);
            var better = Candidate("Better 192", "MP3 192kbps", score: 10);

            var selection = Select([same, unknown, better], existingKbps: 128);

            Assert.Same(better, selection.Best);
            Assert.Equal(2, selection.Rejections.Count);
        }

        [Fact]
        public void Select_DoesNotFetchTheSameReleaseAgain()
        {
            var tried = Candidate("Overstated 320", "MP3 320kbps", score: 90);
            var other = Candidate("Other 192", "MP3 192kbps", score: 10);

            Assert.Same(other, Select([tried, other], 64, Grabbed(tried, DownloadStatus.QualitySkipped)).Best);
            Assert.Same(other, Select([tried, other], 64, Grabbed(tried, DownloadStatus.Moved)).Best);
        }

        [Fact]
        public void Select_LeavesFailedDownloadsToTheBlocklist()
        {
            var failedBefore = Candidate("Book 320", "MP3 320kbps", score: 90);

            Assert.Same(failedBefore, Select([failedBefore], 64, Grabbed(failedBefore, DownloadStatus.Failed)).Best);
        }

        [Fact]
        public void Select_ReturnsNothingWhenTheExistingCopyIsAsGood()
        {
            Assert.Null(Select([Candidate("Book 320", "MP3 320kbps", score: 90)], existingKbps: 320).Best);
        }

        private static UpgradeSelection Select(
            AutomaticCandidateScore[] candidates,
            int existingKbps,
            params Download[] earlier) =>
            UpgradeCandidatePolicy.Select(
                new AutomaticSearchAssessment("target", candidates),
                Profile(),
                [new AudiobookFile { AudiobookId = 1, Codec = "mp3", Format = "mp3", Bitrate = existingKbps * 1000, DurationSeconds = TenHours }],
                earlier);

        private static AutomaticCandidateScore Candidate(string title, string quality, int score)
        {
            var release = Torrent(title, quality, 100);
            return new AutomaticCandidateScore(
                new QualityScore { SearchResult = release, TotalScore = score },
                new BookIdentityAssessment(BookIdentityStatus.ConfirmedIdentifier, "test"),
                SearchCandidateFingerprint.Compute(release));
        }

        private static Download Grabbed(AutomaticCandidateScore candidate, DownloadStatus status) => new()
        {
            AudiobookId = 1,
            Title = candidate.SearchResult.Title,
            Status = status,
            Metadata = new Dictionary<string, object>
            {
                [ReleaseIdentity.MetadataKey] = ReleaseIdentity.For(candidate.SearchResult)!
            }
        };

        private static SearchResult Torrent(string title, string? quality, int actualKbps) => new()
        {
            Id = title,
            Title = title,
            Quality = quality,
            Size = (long)(actualKbps * 1000d / 8d * TenHours),
            DownloadType = "Torrent",
            TorrentUrl = "https://indexer.test/" + Uri.EscapeDataString(title)
        };

        private static QualityProfile Profile()
        {
            string[] best =
            [
                "AAC 320kbps", "MP3 320kbps", "AAC 256kbps", "MP3 256kbps", "AAC 192kbps", "MP3 192kbps",
                "AAC 128kbps", "MP3 128kbps", "AAC 64kbps", "MP3 64kbps"
            ];
            return new QualityProfile
            {
                Name = "Upgrades",
                CutoffQuality = "MP3 320kbps",
                Qualities = [.. best.Select((name, index) => new QualityDefinition { Quality = name, Allowed = true, Priority = index })]
            };
        }
    }
}
