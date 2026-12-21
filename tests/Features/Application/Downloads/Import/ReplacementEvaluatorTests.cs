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
        [InlineData(30 * 3600, 170, null)]
        [InlineData(30 * 3600, 900, ReplacementOutcome.Hold)]
        [InlineData(30 * 3600, 1800, ReplacementOutcome.Review)]
        [InlineData(600, 80, null)]
        public void AMissingChapterIsNoticedHoweverLongTheBookIs(double seconds, double missing, string? code)
        {
            var old = Audio("mp3", 64, seconds);
            var next = Audio("mp3", 128, seconds - missing);
            if (code == null)
            {
                Assert.True(Evaluate([old], [next], null));
            }
            else
            {
                var stop = Assert.Throws<ApplicationConflictException>(() => Evaluate([old], [next], null));
                Assert.Equal(code, stop.Code);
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
        [InlineData(new[] { 31, 32, 33 }, null)]
        [InlineData(new[] { 31, 33 }, 32)]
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
        [InlineData("Various", "Michael Kramer", false)]
        [InlineData("Jean-Luc Picard", "Jean Luc Picard", false)]
        [InlineData("José Ruiz", "Jose Ruiz", false)]
        [InlineData("Bill Bryson", "William Bryson", false)]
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

        [Theory]
        [InlineData("Neil Gaiman", "George Guidall", true)]
        [InlineData("Neil Gaiman", "Neil Gaiman", false)]
        public void TheListedNarratorIsUsedWhenTheExistingFilesNameNone(string listed, string tagged, bool held)
        {
            var next = Audio("mp3", 128);
            next.Narrator = tagged;
            ReplacementContext book = new(Authors: ["Neil Gaiman"], Narrators: [listed]);
            var code = Record.Exception(() => Evaluate([Audio("mp3", 64)], [next], null, book)) is ApplicationConflictException stop
                ? stop.Code
                : null;

            Assert.Equal(held ? ReplacementOutcome.Hold : null, code);
        }

        [Fact]
        public void AHeldReplacementSaysWhichNarratorsDiffer()
        {
            var next = Audio("mp3", 128);
            next.Narrator = "Simon & Schuster Audio";
            ReplacementContext book = new(Authors: ["Anthony Doerr"], Narrators: ["Zach Appelman"]);

            var stop = Assert.IsType<ApplicationConflictException>(
                Record.Exception(() => Evaluate([Audio("mp3", 64)], [next], null, book)));

            Assert.Contains("\"Simon & Schuster Audio\"", stop.Message);
            Assert.Contains("\"Zach Appelman\"", stop.Message);
        }

        [Fact]
        public void AShortIntroDoesNotDecideForTheWholeBook()
        {
            var profile = Profile(GroupedByCodec);

            // The new credits are a rung lower, and the old intro a rung higher, than the rest.
            Assert.True(Evaluate([Audio("mp3", 64, 35900), Audio("mp3", 128, 100)],
                [Audio("mp3", 128, 35900), Audio("mp3", 64, 100)], profile));
            // Half the book is not an intro.
            Assert.False(Evaluate([Audio("mp3", 64)], [Audio("mp3", 128, 18000), Audio("mp3", 64, 18000)], profile));
        }

        [Fact]
        public void AMostlyLosslessCopyIsNotReplacedBecauseItsIntroIsLossy()
        {
            var flac = Audio("flac", 700, 35900);
            Assert.False(Evaluate([flac, Audio("mp3", 64, 100)], [Audio("mp3", 320)],
                Profile(["MP3 320kbps", "MP3 64kbps", "FLAC"])));
        }

        [Fact]
        public void AnExistingCopyThatIsALittleShortIsNotTheReleasesFault()
        {
            var stop = Assert.Throws<ApplicationConflictException>(() => Evaluate(
                [Audio("mp3", 64, 19 * 3600)], [Audio("mp3", 128, 20 * 3600)], null, new(ListedSeconds: 20 * 3600)));

            Assert.Equal(ReplacementOutcome.Hold, stop.Code);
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
