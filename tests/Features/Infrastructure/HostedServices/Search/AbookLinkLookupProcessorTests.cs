using Listenarr.Infrastructure.Search.Providers.AbookLink;
using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;
using Listenarr.Tests.Features.Infrastructure.Search.Providers.AbookLink;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.HostedServices.Search;

[Trait("Name", nameof(AbookLinkLookupProcessorTests))]
[Trait("Category", "AbookLink")]
public sealed class AbookLinkLookupProcessorTests : BaseTests
{
    private readonly Mock<IDownloadService> _downloads = new();
    private readonly Mock<IUsenetPostFinder> _finder = new();
    private readonly Mock<IDownloadClientGateway> _gateway = new();
    private readonly AbookLinkBudget _budget = AbookLinkTestSite.Budget();
    private readonly AbookLinkSchedule _schedule = new(TimeProvider.System);
    private readonly AbookLinkFirstList _first = new(null, NullLogger<AbookLinkFirstList>.Instance);
    private readonly List<TimeSpan> _pauses = [];
    private readonly AbookLinkErrand _errand;

    public AbookLinkLookupProcessorTests() => _errand = AbookLinkTestSite.Errand(_pauses);

    [Fact]
    public async Task RunCycleAsync_LooksOneBookUpAndDownloadsIt()
    {
        var release = AbookLinkTestSite.Release(5, "Andy Weir - Artemis (2017)", "Andy Weir", "Artemis (2017)");
        var other = AbookLinkTestSite.Release(6, "Andy Weir - Artemis Rising (2019)", "Andy Weir", "Artemis Rising (2019)");
        var site = new AbookLinkTestSite(url => AbookLinkTestSite.Json(
            url.Contains("/books?", StringComparison.Ordinal) ? $$"""{"items":[{{other}},{{release}}]}""" : release));
        var processor = await StartAsync(site);
        var older = await AddBookAsync("Another Book", "Somebody Else");
        var newest = await AddBookAsync("Artemis", "Andy Weir");

        await RunAsync(processor);

        // One search, and the page of the release that is this book.
        Assert.Equal(2, site.Requests.Count);
        Assert.EndsWith("/books/5", site.Requests[1], StringComparison.Ordinal);
        _downloads.Verify(service => service.StartDownloadAsync(
            It.Is<SearchResult>(result => result.Id == "abook-link-5"), "sab", newest.Id), Times.Once);
        Assert.NotNull(_budget.LookedUpAt(newest.Id));
        Assert.Null(_budget.LookedUpAt(older.Id));
        Assert.Equal("Sent to Test Client.", Assert.Single(_schedule.Latest).Result);
        // Before the page, and before the unlock.
        Assert.Equal(2, _pauses.Count);
        Assert.InRange(_pauses[1].TotalSeconds, 45, 240);
        Assert.True(_errand.IsAutomatic);
        Assert.False(_errand.NzbKingFirst);
    }

    [Fact]
    public async Task RunCycleAsync_WaitsForItsMoment()
    {
        var site = new AbookLinkTestSite(_ => AbookLinkTestSite.Json("""{"items":[]}"""));
        var processor = await StartAsync(site);
        await AddBookAsync("The Martian", "Andy Weir");

        await processor.RunCycleAsync(CancellationToken.None);

        Assert.Empty(site.Requests);
        Assert.True(_schedule.Next > DateTimeOffset.UtcNow);
    }

    [Fact]
    public async Task RunCycleAsync_BookOfTheUsersList_GoesFirstAndIsUnblocked()
    {
        const string Title = "Andy Weir - The Martian (2014)";
        var site = MartianSite(Title);
        var processor = await StartAsync(site);
        var chosen = await AddBookAsync("The Martian", "Andy Weir");
        var newest = await AddBookAsync("Another Book", "Somebody Else");
        var blocklist = _provider.GetRequiredService<IBlocklistService>();
        await blocklist.BlockAsync(chosen.Id, "one", Title, 5, "Not found");
        await blocklist.BlockAsync(chosen.Id, "two", "Another release", 5, "Broken");
        _budget.MarkLookedUp(chosen.Id);
        // The first of them is no longer in the library.
        _first.Replace([new AbookLinkFirst(4711, "Gone"), new AbookLinkFirst(chosen.Id, Title)]);

        await RunAsync(processor);

        _downloads.Verify(service => service.StartDownloadAsync(It.IsAny<SearchResult>(), "sab", chosen.Id), Times.Once);
        Assert.Equal("Another release", Assert.Single(await blocklist.GetForAudiobookAsync(chosen.Id)).Title);
        Assert.Empty(_first.Items);
        Assert.True(_errand.NzbKingFirst);
        Assert.Null(_budget.LookedUpAt(newest.Id));
    }

    [Fact]
    public async Task RunCycleAsync_BlockedRelease_IsNotTriedAgain()
    {
        const string Title = "Andy Weir - The Martian (2014)";
        var site = MartianSite(Title);
        var processor = await StartAsync(site);
        var book = await AddBookAsync("The Martian", "Andy Weir");
        await _provider.GetRequiredService<IBlocklistService>().BlockAsync(book.Id, "one", Title, 5, "Not found");

        await RunAsync(processor);

        Assert.Single(site.Requests);
        _downloads.Verify(
            service => service.StartDownloadAsync(It.IsAny<SearchResult>(), It.IsAny<string>(), It.IsAny<int?>()), Times.Never);
        Assert.Contains("none that fits", Assert.Single(_schedule.Latest).Result, StringComparison.Ordinal);
    }

    [Fact]
    public async Task RunCycleAsync_DownloadClientDown_UnlocksNothingAndKeepsTheBook()
    {
        const string Title = "Andy Weir - The Martian (2014)";
        var processor = await StartAsync(MartianSite(Title));
        _gateway.Setup(gateway => gateway.TestConnectionAsync(It.IsAny<DownloadClientConfiguration>(), It.IsAny<CancellationToken>()))
            .ReturnsAsync((false, "Refused"));
        var book = await AddBookAsync("The Martian", "Andy Weir");
        _first.Replace([new AbookLinkFirst(book.Id, Title)]);

        await RunAsync(processor);

        _downloads.Verify(
            service => service.StartDownloadAsync(It.IsAny<SearchResult>(), It.IsAny<string>(), It.IsAny<int?>()), Times.Never);
        Assert.Single(_first.Items);
        Assert.Null(_budget.LookedUpAt(book.Id));
    }

    [Fact]
    public async Task RunCycleAsync_DoesNotAskForABookAgainWithinThirtyDays()
    {
        var site = new AbookLinkTestSite(_ => AbookLinkTestSite.Json("""{"items":[]}"""));
        var processor = await StartAsync(site);
        await AddBookAsync("The Martian", "Andy Weir");

        await RunAsync(processor);
        await RunAsync(processor);

        Assert.Single(site.Requests);
    }

    [Theory]
    [InlineData(false, true, false)]
    [InlineData(true, false, false)]
    [InlineData(true, true, true)]
    public async Task RunCycleAsync_AsksNothingWhenOffOrWhenTheFilesCannotBeFetched(bool enabled, bool searched, bool finderWaits)
    {
        var site = new AbookLinkTestSite(_ => AbookLinkTestSite.Json("""{"items":[]}"""));
        var processor = await StartAsync(site, enabled);
        if (finderWaits)
        {
            _finder.Setup(finder => finder.ReasonToWait).Returns("Later");
        }

        // The other indexers come first.
        await AddBookAsync("Artemis", "Andy Weir", searched);

        await RunAsync(processor);

        Assert.Empty(site.Requests);
    }

    [Fact]
    public async Task RunCycleAsync_ErrorOfTheSite_GivesTheBookItsTurnAgain()
    {
        var site = new AbookLinkTestSite(_ => AbookLinkTestSite.Error(System.Net.HttpStatusCode.InternalServerError, "oops"));
        var processor = await StartAsync(site);
        var book = await AddBookAsync("Artemis", "Andy Weir");

        await RunAsync(processor);
        await RunAsync(processor);

        Assert.Null(_budget.LookedUpAt(book.Id));
        Assert.Single(site.Requests);
    }

    private static AbookLinkTestSite MartianSite(string title)
    {
        var release = AbookLinkTestSite.Release(8, title, "Andy Weir", "The Martian (2014)");
        return new AbookLinkTestSite(url => AbookLinkTestSite.Json(
            url.Contains("/books?", StringComparison.Ordinal) ? $$"""{"items":[{{release}}]}""" : release));
    }

    /// <summary>Runs a cycle at a moment that is right for a book.</summary>
    private Task RunAsync(AbookLinkLookupProcessor processor)
    {
        _schedule.AskNow();
        return processor.RunCycleAsync(CancellationToken.None);
    }

    private async Task<Audiobook> AddBookAsync(string title, string author, bool searched = true)
    {
        var profile = await _qualityProfileRepository.AddAsync(new QualityProfileBuilder().WithName(title).Build());
        var book = new AudiobookBuilder()
            .WithTitle(title)
            .WithAuthor(author)
            .WithMonitored()
            .WithQualityProfile(profile)
            .Build();
        book.LastSearchTime = searched ? DateTime.UtcNow : null;
        return await _audiobookRepository.AddAsync(book);
    }

    private async Task<AbookLinkLookupProcessor> StartAsync(AbookLinkTestSite site, bool enabled = true)
    {
        _downloads.Setup(service => service.StartDownloadAsync(It.IsAny<SearchResult>(), It.IsAny<string>(), It.IsAny<int?>()))
            .ReturnsAsync("download");
        var configuration = new Mock<IConfigurationService>();
        var client = new DownloadClientConfigurationBuilder()
            .WithId("sab").WithName("Test Client").WithType("sabnzbd").WithEnabled().Build();
        configuration.Setup(service => service.GetDownloadClientConfigurationsAsync()).ReturnsAsync([client]);
        configuration.Setup(service => service.GetDownloadClientConfigurationAsync("sab")).ReturnsAsync(client);
        _gateway.Setup(gateway => gateway.TestConnectionAsync(It.IsAny<DownloadClientConfiguration>(), It.IsAny<CancellationToken>()))
            .ReturnsAsync((true, "OK"));
        configuration.Setup(service => service.GetApplicationSettingsAsync()).ReturnsAsync(new ApplicationSettings());
        Init(services => services
            .WithSingleton<IDownloadService>(_downloads.Object)
            .WithSingleton<IConfigurationService>(configuration.Object)
            .WithSingleton<IUsenetPostFinder>(_finder.Object)
            .WithSingleton<IDownloadClientGateway>(_gateway.Object)
            .WithSingleton<AbookLinkErrand>(_errand)
            .WithSingleton<AbookLinkBudget>(_budget)
            .WithSingleton<AbookLinkCatalogue>(
                new AbookLinkCatalogue(site.Client(_budget), _errand, NullLogger<AbookLinkCatalogue>.Instance)));
        var indexer = new IndexerBuilder()
            .WithName("abook.link")
            .WithType("Usenet")
            .WithImplementation("AbookLink")
            .WithUrl("https://abook.link")
            .WithApiKey(AbookLinkTestSite.Key)
            .Build();
        indexer.IsEnabled = enabled;
        await _indexerRepository.AddAsync(indexer);
        return new AbookLinkLookupProcessor(
            _provider.GetRequiredService<IServiceScopeFactory>(),
            _budget,
            _schedule,
            _first,
            NullLogger<AbookLinkLookupProcessor>.Instance);
    }
}
