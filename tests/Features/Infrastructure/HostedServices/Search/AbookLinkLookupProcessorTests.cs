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
    private readonly AbookLinkBudget _budget = AbookLinkTestSite.Budget();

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

        await processor.RunCycleAsync(CancellationToken.None);

        // One search, and the page of the release that is this book.
        Assert.Equal(2, site.Requests.Count);
        Assert.EndsWith("/books/5", site.Requests[1], StringComparison.Ordinal);
        _downloads.Verify(service => service.StartDownloadAsync(
            It.Is<SearchResult>(result => result.Id == "abook-link-5"), "sab", newest.Id), Times.Once);
        Assert.NotNull(_budget.LookedUpAt(newest.Id));
        Assert.Null(_budget.LookedUpAt(older.Id));
    }

    [Fact]
    public async Task RunCycleAsync_DoesNotAskForABookAgainWithinThirtyDays()
    {
        var site = new AbookLinkTestSite(_ => AbookLinkTestSite.Json("""{"items":[]}"""));
        var processor = await StartAsync(site);
        await AddBookAsync("The Martian", "Andy Weir");

        await processor.RunCycleAsync(CancellationToken.None);
        await processor.RunCycleAsync(CancellationToken.None);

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

        await processor.RunCycleAsync(CancellationToken.None);

        Assert.Empty(site.Requests);
    }

    [Fact]
    public async Task RunCycleAsync_ErrorOfTheSite_GivesTheBookItsTurnAgain()
    {
        var site = new AbookLinkTestSite(_ => AbookLinkTestSite.Error(System.Net.HttpStatusCode.InternalServerError, "oops"));
        var processor = await StartAsync(site);
        var book = await AddBookAsync("Artemis", "Andy Weir");

        await processor.RunCycleAsync(CancellationToken.None);
        await processor.RunCycleAsync(CancellationToken.None);

        Assert.Null(_budget.LookedUpAt(book.Id));
        Assert.Single(site.Requests);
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
        configuration.Setup(service => service.GetDownloadClientConfigurationsAsync())
            .ReturnsAsync([new DownloadClientConfigurationBuilder().WithId("sab").WithType("sabnzbd").WithEnabled().Build()]);
        configuration.Setup(service => service.GetApplicationSettingsAsync()).ReturnsAsync(new ApplicationSettings());
        Init(services => services
            .WithSingleton<IDownloadService>(_downloads.Object)
            .WithSingleton<IConfigurationService>(configuration.Object)
            .WithSingleton<IUsenetPostFinder>(_finder.Object)
            .WithSingleton<AbookLinkBudget>(_budget)
            .WithSingleton<AbookLinkCatalogue>(
                new AbookLinkCatalogue(site.Client(_budget), NullLogger<AbookLinkCatalogue>.Instance)));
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
            NullLogger<AbookLinkLookupProcessor>.Instance);
    }
}
