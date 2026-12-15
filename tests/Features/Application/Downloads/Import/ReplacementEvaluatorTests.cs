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
using Listenarr.Application.Common.Exceptions;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Application.Downloads.Import
{
    [Trait("Name", nameof(ReplacementEvaluatorTests))]
    [Trait("Category", "Downloads")]
    public sealed class ReplacementEvaluatorTests : BaseTests
    {
        private const double TenHours = 36000;

        // Listenarr's original order: every AAC bitrate above every MP3 one.
        private static readonly string[] GroupedByCodec =
        [
            "AAC 320kbps", "AAC 256kbps", "AAC 192kbps", "AAC 128kbps", "AAC 64kbps",
            "MP3 320kbps", "MP3 256kbps", "MP3 192kbps", "MP3 128kbps", "MP3 64kbps"
        ];

        [Theory]
        [InlineData("mp3", 320, "aac", 64, false)]
        [InlineData("mp3", 128, "aac", 32, false)]
        [InlineData("mp3", 128, "aac", 64, false)]
        [InlineData("mp3", 128, "aac", 128, true)]
        [InlineData("mp3", 64, "mp3", 320, true)]
        public void ACodecRankedHigherMustStillSoundAsGood(string oldCodec, int oldKbps, string newCodec, int newKbps, bool expected)
        {
            Assert.Equal(expected, Evaluate([Audio(oldCodec, oldKbps)], [Audio(newCodec, newKbps)], Profile(GroupedByCodec)));
        }

        [Fact]
        public void UntickingTheQualityYouOwnDoesNotMakeYourCopyWorthless()
        {
            var profile = Profile(GroupedByCodec);
            profile.Qualities.Single(quality => quality.Quality == "MP3 320kbps").Allowed = false;

            Assert.False(Evaluate([Audio("mp3", 320)], [Audio("mp3", 128)], profile));
        }

        [Fact]
        public void ACopyBelowTheLowestQualityCanBeReplacedByThatQuality()
        {
            Assert.True(Evaluate([Audio("mp3", 32)], [Audio("mp3", 64)], Profile(GroupedByCodec)));
        }

        [Fact]
        public void AnExistingFormatTheProfileDoesNotListIsHeldWithoutBlamingTheRelease()
        {
            var stop = Assert.Throws<ApplicationConflictException>(() =>
                Evaluate([Audio("flac", 700)], [Audio("mp3", 320)], Profile(GroupedByCodec)));

            Assert.Equal(ReplacementOutcome.Hold, stop.Code);
        }

        [Theory]
        [InlineData(30 * 3600, 170, true)]
        [InlineData(30 * 3600, 900, false)]
        [InlineData(600, 80, true)]
        public void AMissingChapterIsNoticedHoweverLongTheBookIs(double seconds, double missing, bool accepted)
        {
            var old = Audio("mp3", 64, seconds);
            var next = Audio("mp3", 128, seconds - missing);
            if (accepted)
            {
                Assert.True(Evaluate([old], [next], null));
            }
            else
            {
                var stop = Assert.Throws<ApplicationConflictException>(() => Evaluate([old], [next], null));
                Assert.Equal(ReplacementOutcome.Review, stop.Code);
                Assert.Contains("shorter", stop.Message, StringComparison.Ordinal);
            }
        }

        [Theory]
        [InlineData(TenHours * 2)]
        [InlineData(TenHours / 3)]
        public void AnIncompleteOrDoubledExistingCopyIsNotTheReleasesFault(double existingSeconds)
        {
            var stop = Assert.Throws<ApplicationConflictException>(() => Evaluate(
                [Audio("mp3", 64, existingSeconds)], [Audio("mp3", 128)], null, new(ListedSeconds: TenHours)));

            Assert.Equal(ReplacementOutcome.Hold, stop.Code);
        }

        [Theory]
        [InlineData(new[] { 1, 2, 3 }, null)]
        [InlineData(new[] { 0, 1, 2 }, null)]
        [InlineData(new[] { 1, 2, 4 }, 3)]
        [InlineData(new[] { 2, 3, 4 }, 1)]
        [InlineData(new[] { 1, 1, 1 }, null)]
        public void FirstMissingTrack_ReadsOnlyCleanSequences(int[] tracks, int? expected)
        {
            Assert.Equal(expected, ReplacementEvaluator.FirstMissingTrack(
                [.. tracks.Select(track => new AudioMetadata { TrackNumber = track })]));
        }

        [Fact]
        public void FirstMissingTrack_FollowsTracksThatRestartOnEachDisc()
        {
            AudioMetadata Track(int disc, int number) => new() { DiscNumber = disc, TrackNumber = number };

            Assert.Null(ReplacementEvaluator.FirstMissingTrack([Track(1, 1), Track(1, 2), Track(2, 1), Track(2, 2)]));
            Assert.Equal(2, ReplacementEvaluator.FirstMissingTrack([Track(1, 1), Track(1, 2), Track(2, 1), Track(2, 3)]));
        }

        [Theory]
        [InlineData("Michael Kramer", "Michael Page", true)]
        [InlineData("Michael Kramer, Kate Reading", "Read by Michael Kramer", false)]
        [InlineData("Dale, Jim", "Jim Dale", false)]
        [InlineData("Brandon Sanderson", "Michael Kramer", false)]
        [InlineData(null, "Michael Kramer", false)]
        public void NarratorsAreComparedAsPeople(string? before, string? after, bool conflict)
        {
            var old = Audio("mp3", 64);
            old.Narrator = before;
            var next = Audio("mp3", 128);
            next.Narrator = after;
            ReplacementContext book = new(Authors: ["Brandon Sanderson"]);
            if (conflict)
            {
                Assert.Throws<ApplicationConflictException>(() => Evaluate([old], [next], null, book));
            }
            else
            {
                Assert.True(Evaluate([old], [next], null, book));
            }
        }

        private static bool Evaluate(
            AudioMetadata[] existing,
            AudioMetadata[] candidates,
            QualityProfile? profile,
            ReplacementContext? context = null) =>
            ReplacementEvaluator.IsCompleteUpgrade(existing, candidates, profile, approved: false, context);

        private static AudioMetadata Audio(string codec, int kbps, double seconds = TenHours) => new()
        {
            HasAudioStream = true,
            Codec = codec,
            Format = codec,
            BitRate = kbps * 1000,
            Duration = TimeSpan.FromSeconds(seconds)
        };

        private static QualityProfile Profile(string[] best) => new()
        {
            Name = "Order",
            CutoffQuality = best[0],
            Qualities = [.. best.Select((name, index) => new QualityDefinition { Quality = name, Priority = index })]
        };
    }
}
