using Listenarr.Infrastructure.Search.Providers.AbookLink;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Infrastructure.Search.Providers.AbookLink;

[Trait("Name", nameof(AbookLinkResultMapperTests))]
[Trait("Category", "Search")]
public sealed class AbookLinkResultMapperTests : BaseTests
{
    [Theory]
    [InlineData("13h 14m", 794)]
    [InlineData("9h", 540)]
    [InlineData("45 minutes", 45)]
    [InlineData("6 hrs, 20 mins", 380)]
    [InlineData("06:11:00", 371)]
    [InlineData("unknown", null)]
    [InlineData(null, null)]
    public void ReadDuration_UnderstandsHowPeopleWriteIt(string? text, int? minutes) =>
        Assert.Equal(minutes, (int?)AbookLinkResultMapper.ReadDuration(text)?.TotalMinutes);

    [Theory]
    [InlineData("MP3", 290_000_000, 600, "MP3 64kbps")]
    [InlineData("MP3", 560_000_000, 600, "MP3 128kbps")]
    [InlineData("M4B", 290_000_000, 600, "AAC 64kbps")]
    [InlineData("FLAC", 0, 0, "FLAC")]
    [InlineData("MP3", 0, 600, null)]
    [InlineData("MP3", 290_000_000, 0, null)]
    [InlineData(null, 290_000_000, 600, null)]
    public void EstimateQuality_OnlySaysWhatTheSizeShows(string? format, long size, int minutes, string? expected) =>
        Assert.Equal(expected, AbookLinkResultMapper.EstimateQuality(format, size, TimeSpan.FromMinutes(minutes)));

    [Theory]
    [InlineData("Tom Hawk 01 - Hawk's Justice (2026)", "Hawk's Justice")]
    [InlineData("Little Fires Everywhere (2017)", "Little Fires Everywhere")]
    [InlineData("Wine - A Global History", "Wine - A Global History")]
    [InlineData("1984", "1984")]
    public void CleanTitle_TakesOutSeriesAndYear(string title, string expected) =>
        Assert.Equal(expected, AbookLinkResultMapper.CleanTitle(title));

    [Theory]
    [InlineData("https://abook.link/d/113362", 113362L)]
    [InlineData("https://abook.link/d/113362-jim-ross", 113362L)]
    [InlineData("http://abook.link/d/113362", null)]
    [InlineData("https://abook.link/books/113362", null)]
    public void ReadId_OnlyFromTheSite(string url, long? expected) =>
        Assert.Equal(expected, AbookLinkResultMapper.ReadId(url));
}
