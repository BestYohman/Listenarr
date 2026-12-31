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
using System.Text.Json;
using Listenarr.Application.Mapping;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Infrastructure.DownloadClients
{
    /// <summary>When a download counts as finished, failed or safe to clear away.</summary>
    [Trait("Name", nameof(FinishedDownloadTests))]
    [Trait("Category", "DownloadClients")]
    public sealed class FinishedDownloadTests : BaseTests
    {
        private static readonly DownloadClientConfiguration Client = new() { Id = "client", Name = "Client" };

        [Theory]
        [InlineData("Completed", DownloadStatus.Completed)]
        [InlineData("Extracting", DownloadStatus.Downloading)]
        [InlineData("Verifying", DownloadStatus.Downloading)]
        [InlineData("Queued", DownloadStatus.Downloading)]
        [InlineData("Failed", DownloadStatus.Failed)]
        public void Sabnzbd_AJobStillBeingProcessedIsNotFinished(string status, DownloadStatus expected)
        {
            var item = SabnzbdResponseMapper.MapHistorySlotToQueueItem(
                Client, Json($$"""{"nzo_id":"a","name":"Book","status":"{{status}}","bytes":1000}"""), string.Empty, new HashSet<string>());

            Assert.Equal(expected, Poll(item!).Status);
        }

        [Fact]
        public void Sabnzbd_AFailedJobCarriesSabnzbdsReason()
        {
            var failed = SabnzbdResponseMapper.MapHistorySlotToQueueItem(
                Client,
                Json("""{"nzo_id":"a","name":"Book","status":"Failed","bytes":1000,"fail_message":"Aborted, cannot be completed"}"""),
                string.Empty,
                new HashSet<string>());
            var silent = SabnzbdResponseMapper.MapHistorySlotToQueueItem(
                Client, Json("""{"nzo_id":"b","name":"Book","status":"Failed","bytes":1000}"""), string.Empty, new HashSet<string>());
            var done = SabnzbdResponseMapper.MapHistorySlotToQueueItem(
                Client, Json("""{"nzo_id":"c","name":"Book","status":"Completed","bytes":1000}"""), string.Empty, new HashSet<string>());

            Assert.Equal("SABnzbd: Aborted, cannot be completed", failed!.ErrorMessage);
            Assert.Equal("SABnzbd marked the download as failed without a reason", silent!.ErrorMessage);
            Assert.Null(done!.ErrorMessage);
        }

        [Fact]
        public void Sabnzbd_OnlyAFinishedJobGivesUpItsFiles()
        {
            Assert.True(SabnzbdResponseMapper.MapHistorySlotToDownloadClientItem(
                Client, Json("""{"nzo_id":"a","status":"Completed","name":"A Book","storage":"/done/A Book"}"""), string.Empty)!.CanMoveFiles);
            Assert.Null(SabnzbdResponseMapper.MapHistorySlotToDownloadClientItem(
                Client, Json("""{"nzo_id":"a","status":"Extracting"}"""), string.Empty));
        }

        [Theory]
        // Received more than the size because pieces were fetched twice, with some still missing.
        [InlineData("stalledDL", 0.99, 1200, 10, DownloadStatus.Downloading)]
        [InlineData("moving", 1.0, 1000, 0, DownloadStatus.Downloading)]
        [InlineData("stalledUP", 1.0, 1000, 0, DownloadStatus.Completed)]
        [InlineData("stoppedUP", 1.0, 1000, 0, DownloadStatus.Completed)]
        [InlineData("error", 0.5, 500, 500, DownloadStatus.Paused)]
        [InlineData("missingFiles", 1.0, 1000, 0, DownloadStatus.Paused)]
        public void Qbittorrent_ATorrentIsFinishedWhenNothingIsLeftAndItIsInPlace(
            string state, double progress, long received, long left, DownloadStatus expected)
        {
            var torrent = JsonSerializer.Deserialize<Dictionary<string, JsonElement>>(JsonSerializer.Serialize(new
            {
                name = "Book",
                hash = "abc",
                state,
                progress,
                size = 1000,
                downloaded = received,
                amount_left = left,
                save_path = "/downloads"
            }))!;

            var download = Poll(QbittorrentResponseMapper.MapQueueItem(torrent, Client, []));

            Assert.Equal(expected, download.Status);
            Assert.Equal(state is "error" or "missingFiles", !string.IsNullOrEmpty(download.ErrorMessage));
        }

        [Fact]
        public void AnUnreachableDriveIsWaitedForAndAnOrdinaryFailureIsNot()
        {
            Assert.False(DownloadProcessingJobProcessor.IsUnreachable(null));
            Assert.False(DownloadProcessingJobProcessor.IsUnreachable(Path.Join(FileService.GetTempPath(), "gone", "book")));

            var start = new DateTime(2026, 1, 1, 0, 0, 0, DateTimeKind.Utc);
            var job = new DownloadProcessingJob();
            job.WaitForSource("The share cannot be reached", start);
            Assert.Equal(start.AddMinutes(1), job.NextRetryAt);
            job.WaitForSource("The share cannot be reached", start.AddHours(5));
            Assert.Equal(start.AddHours(6), job.NextRetryAt);
            Assert.Equal(ProcessingJobStatus.Pending, job.Status);
            Assert.Equal(0, job.RetryCount);

            job.WaitForSource("The share cannot be reached", start.AddDays(15));
            Assert.Equal(ProcessingJobStatus.Failed, job.Status);
        }

        [Fact]
        public async Task AFinishedUsenetFolderIsOnlyDeletedWhenItIsItsOwn()
        {
            var downloads = FileService.GetTempDirectory("usenet-complete");
            var job = Directory.CreateDirectory(Path.Join(downloads, "Book")).FullName;
            var library = FileService.GetTempDirectory("usenet-library");
            var imported = await FileService.GetFileAsync(library, "Book.mp3", "audio");

            Assert.Null(UsenetSourceGuard.ReasonToKeep(job, [library], [Path.Join(downloads, "Other")], [imported]));
            Assert.NotNull(UsenetSourceGuard.ReasonToKeep(Path.GetPathRoot(job)!, [library], [], [imported]));
            Assert.NotNull(UsenetSourceGuard.ReasonToKeep(job, [downloads], [], [imported]));
            Assert.NotNull(UsenetSourceGuard.ReasonToKeep(downloads, [library], [job], [imported]));
            Assert.NotNull(UsenetSourceGuard.ReasonToKeep(job, [library], [], []));
            Assert.NotNull(UsenetSourceGuard.ReasonToKeep(job, [library], [], [Path.Join(library, "missing.mp3")]));
        }

        [Fact]
        public async Task AUsenetFolderThatOtherDownloadsShareIsKept()
        {
            var downloads = FileService.GetTempDirectory("usenet-shared");
            var job = Directory.CreateDirectory(Path.Join(downloads, "Andy Weir - Artemis (2017)")).FullName;
            var book = await FileService.GetFileAsync(job, "Artemis.m4b", "audio");
            await FileService.GetFileAsync(job, "Artemis.vol01+02.par2", "repair");

            Assert.Null(UsenetSourceGuard.ReasonNotItsOwn(job, "Andy.Weir-Artemis.2017", [book]));
            Assert.NotNull(UsenetSourceGuard.ReasonNotItsOwn(job, "Andy.Weir-Artemis.2017", []));
            Assert.NotNull(UsenetSourceGuard.ReasonNotItsOwn(downloads, "Andy.Weir-Artemis.2017", [book]));

            await FileService.GetFileAsync(job, "Project Hail Mary.m4b", "another book");
            Assert.NotNull(UsenetSourceGuard.ReasonNotItsOwn(job, "Andy.Weir-Artemis.2017", [book]));
            Assert.Equal("C:\\Downloads\\a.mp3", UsenetSourceGuard.SourceOf("""{"SourcePath":"C:\\Downloads\\a.mp3","FinalPath":"E:\\Books\\a.mp3"}"""));
            Assert.Null(UsenetSourceGuard.SourceOf("""{"SourcePath":"C:\\Downloads\\a.epub","FinalPath":null}"""));
            Assert.True(UsenetSourceGuard.IsNamedAfter("/done/Artemis 2017/Artemis (Unabridged)", "Artemis.2017"));
        }

        [Theory]
        [InlineData("/done/Artemis (2017)/The Series/10. Artemis (64)", "/done/Artemis (2017)")]
        [InlineData("/done/Artemis (2017)/01.mp3", "/done/Artemis (2017)")]
        [InlineData("/done/Artemis (2017)/", "/done/Artemis (2017)")]
        [InlineData("/done/Artemis.2017.1/CD 1", "/done/Artemis.2017.1")]
        [InlineData("D:\\Done\\Artemis 2017\\Series\\Book", "D:\\Done\\Artemis 2017")]
        [InlineData("/done/Artemis 2017 and more/Series/Book", null)]
        [InlineData("/done/audiobooks/Book", null)]
        [InlineData(null, null)]
        public void ABookUnpackedDeeperBelongsToTheFolderOfItsJob(string? path, string? expected)
        {
            Assert.Equal(expected, UsenetSourceGuard.JobFolderOf(path, "Artemis (2017)"));
            Assert.Null(UsenetSourceGuard.JobFolderOf(path, " - "));
        }

        private static Download Poll(QueueItem item) =>
            QueueItemConverter.UpdateFromQueueItem(new Download { Id = "d", Status = DownloadStatus.Downloading }, item);

        private static JsonElement Json(string text) => JsonDocument.Parse(text).RootElement;
    }
}
