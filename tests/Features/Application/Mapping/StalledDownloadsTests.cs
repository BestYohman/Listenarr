using System.Globalization;
using Listenarr.Application.Mapping;
using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Application.Mapping;

[Trait("Name", "StalledDownloadsTests")]
[Trait("Category", "Application")]
public sealed class StalledDownloadsTests : BaseTests
{
    private static QueueItem Torrent(bool stalled, double progress, int? seeders = 0) => new()
    {
        Id = "hash",
        Title = "Seven Up",
        Status = "downloading",
        Progress = progress,
        Size = progress > 0 ? 1000 : 0,
        Downloaded = progress > 0 ? (long)(progress * 10) : 0,
        Stalled = stalled,
        Seeders = seeders,
        DownloadClientType = "qbittorrent",
    };

    private static Download StuckFor(int hours, double? atProgress = null)
    {
        var download = new DownloadBuilder()
            .WithStatus(DownloadStatus.Downloading)
            .WithStartDate(DateTime.UtcNow.AddDays(-5))
            .Build();
        download.SetMetadata(StalledDownloads.StalledSinceKey, DateTime.UtcNow.AddHours(-hours).ToString("O"));
        if (atProgress is { } progress)
        {
            download.SetMetadata(StalledDownloads.StalledAtProgressKey, progress.ToString("R", CultureInfo.InvariantCulture));
        }

        return download;
    }

    [Theory]
    [InlineData(7, true, 0, true)]
    [InlineData(5, true, 0, false)]
    [InlineData(7, false, 0, false)]
    [InlineData(7, true, 12.5, false)]
    public void UpdateFromQueueItem_GivesUpOnlyAfterSixHoursStalledWithNothing(
        int stalledHoursAgo, bool stalled, double progress, bool givesUp)
    {
        var download = StuckFor(stalledHoursAgo);

        QueueItemConverter.UpdateFromQueueItem(download, Torrent(stalled, progress));

        Assert.Equal(givesUp, download.Status == DownloadStatus.Failed);
        Assert.Equal(givesUp ? StalledDownloads.GaveUpMessage(TimeSpan.FromHours(6)) : null, download.ErrorMessage);
        Assert.Equal(stalled, StalledDownloads.IsMoving(download, DateTime.UtcNow) == false);
    }

    [Fact]
    public void UpdateFromQueueItem_APartlyDownloadedTorrentWithNoSeedersIsGivenUpAfterADay()
    {
        var download = StuckFor(25, atProgress: 73.5);

        QueueItemConverter.UpdateFromQueueItem(download, Torrent(stalled: true, progress: 73.5));

        Assert.Equal(DownloadStatus.Failed, download.Status);
        Assert.Equal(StalledDownloads.GaveUpPartwayMessage(TimeSpan.FromHours(24), 73.5), download.ErrorMessage);
        Assert.Contains("73.5% had downloaded", download.ErrorMessage);
    }

    [Fact]
    public void UpdateFromQueueItem_APartlyDownloadedTorrentWithASeederConnectedIsKept()
    {
        var download = StuckFor(100, atProgress: 40);

        QueueItemConverter.UpdateFromQueueItem(download, Torrent(stalled: true, progress: 40, seeders: 1));

        Assert.NotEqual(DownloadStatus.Failed, download.Status);
        Assert.Null(download.GetMetadataString(StalledDownloads.StalledSinceKey));
    }

    [Fact]
    public void UpdateFromQueueItem_NewDataStartsTheClockAgain()
    {
        var download = StuckFor(30, atProgress: 40);

        QueueItemConverter.UpdateFromQueueItem(download, Torrent(stalled: true, progress: 41));

        Assert.NotEqual(DownloadStatus.Failed, download.Status);
        var since = DateTime.Parse(download.GetMetadataString(StalledDownloads.StalledSinceKey)!, CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind);
        Assert.True(DateTime.UtcNow - since.ToUniversalTime() < TimeSpan.FromMinutes(1));
        Assert.Equal("41", download.GetMetadataString(StalledDownloads.StalledAtProgressKey));
    }

    [Fact]
    public void UpdateFromQueueItem_AClockFromTheOlderBuildIsKept()
    {
        // An older build stamped only the time; its clock still counts.
        var download = StuckFor(7);

        QueueItemConverter.UpdateFromQueueItem(download, Torrent(stalled: true, progress: 0));

        Assert.Equal(DownloadStatus.Failed, download.Status);
    }

    [Theory]
    [InlineData(0, 0, 0, false)]
    [InlineData(0, 0, 50, false)]
    [InlineData(2, 0, 0, true)]
    [InlineData(0, 48, 50, true)]
    [InlineData(0, 72, 50, false)]
    public void UpdateFromQueueItem_FollowsTheLimitsInSettings(
        int nothingHours, int partialHours, double progress, bool givesUp)
    {
        var limits = StalledLimits.From(new UpgradeSettings
        {
            StalledGiveUpHours = nothingHours,
            StalledPartialGiveUpHours = partialHours,
        });
        var download = StuckFor(60, atProgress: progress);

        QueueItemConverter.UpdateFromQueueItem(download, Torrent(stalled: true, progress: progress), limits);

        Assert.Equal(givesUp, download.Status == DownloadStatus.Failed);
    }

    [Fact]
    public void UpdateFromQueueItem_TimeWaitingInTheQueueDoesNotCount()
    {
        // Grabbed 8 hours ago, but it sat in qBittorrent's queue until now.
        var download = new DownloadBuilder()
            .WithStatus(DownloadStatus.Downloading)
            .WithStartDate(DateTime.UtcNow.AddHours(-8))
            .Build();

        QueueItemConverter.UpdateFromQueueItem(download, Torrent(stalled: true, progress: 0));

        Assert.NotEqual(DownloadStatus.Failed, download.Status);
        Assert.NotNull(download.GetMetadataString(StalledDownloads.StalledSinceKey));

        // Once it gets data, the clock is cleared.
        QueueItemConverter.UpdateFromQueueItem(download, Torrent(stalled: false, progress: 3));
        Assert.Null(download.GetMetadataString(StalledDownloads.StalledSinceKey));
        Assert.Null(download.GetMetadataString(StalledDownloads.StalledAtProgressKey));
    }

    [Fact]
    public void IsMoving_ANewGrabCountsWhileItWaitsForItsFirstData()
    {
        var download = new DownloadBuilder().WithStartDate(DateTime.UtcNow.AddMinutes(-5)).Build();
        download.SetMetadata(StalledDownloads.StalledKey, true);

        Assert.True(StalledDownloads.IsMoving(download, DateTime.UtcNow));
        Assert.False(StalledDownloads.IsMoving(download, DateTime.UtcNow.AddHours(1)));
    }
}
