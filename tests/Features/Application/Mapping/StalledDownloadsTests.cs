using Listenarr.Application.Mapping;
using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Application.Mapping;

[Trait("Name", "StalledDownloadsTests")]
[Trait("Category", "Application")]
public sealed class StalledDownloadsTests : BaseTests
{
    private static QueueItem Torrent(bool stalled, double progress) => new()
    {
        Id = "hash",
        Title = "Seven Up",
        Status = "downloading",
        Progress = progress,
        Size = progress > 0 ? 1000 : 0,
        Downloaded = progress > 0 ? 10 : 0,
        Stalled = stalled,
        DownloadClientType = "qbittorrent",
    };

    [Theory]
    [InlineData(7, true, 0, true)]
    [InlineData(5, true, 0, false)]
    [InlineData(7, false, 0, false)]
    [InlineData(7, true, 12.5, false)]
    public void UpdateFromQueueItem_GivesUpOnlyAfterSixHoursStalledWithNothing(
        int stalledHoursAgo, bool stalled, double progress, bool givesUp)
    {
        var download = new DownloadBuilder()
            .WithStatus(DownloadStatus.Downloading)
            .WithStartDate(DateTime.UtcNow.AddHours(-10))
            .Build();
        download.SetMetadata(StalledDownloads.StalledSinceKey, DateTime.UtcNow.AddHours(-stalledHoursAgo).ToString("O"));

        QueueItemConverter.UpdateFromQueueItem(download, Torrent(stalled, progress));

        Assert.Equal(givesUp, download.Status == DownloadStatus.Failed);
        Assert.Equal(givesUp ? StalledDownloads.GaveUpMessage : null, download.ErrorMessage);
        Assert.Equal(stalled, StalledDownloads.IsMoving(download, DateTime.UtcNow) == false);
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
