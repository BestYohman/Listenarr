using System.Net;
using Listenarr.Application.Search.Matching;
using Listenarr.Infrastructure.Search.Providers.AbookLink;
using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.Search.Providers.AbookLink;

[Trait("Name", nameof(AbookLinkSearchProviderTests))]
[Trait("Category", "Search")]
public sealed class AbookLinkSearchProviderTests : BaseTests
{
    private readonly Mock<IIndexerRepository> _indexers = new();
    private readonly AbookLinkPause _pause = new(TimeProvider.System);
    private readonly Indexer _indexer = new IndexerBuilder()
        .WithId(7)
        .WithName("abook.link")
        .WithType("Usenet")
        .WithImplementation("AbookLink")
        .WithUrl("https://abook.link")
        .WithApiKey(AbookLinkTestSite.Key)
        .Build();

    [Fact]
    public async Task SearchAsync_ReadsSizeAndLengthSoTheQualityIsKnown()
    {
        const string subject = "Jim Ross - Tom Hawk 01 - Hawk's Justice (2026)";
        const string title = "Tom Hawk 01 - Hawk's Justice (2026)";
        // 10 hours at 64 kbps is 288 MB.
        var site = new AbookLinkTestSite(url => AbookLinkTestSite.Json(url.Contains("/books?", StringComparison.Ordinal)
            ? $$"""{"items":[{{AbookLinkTestSite.Release(113362, subject, "Jim Ross", title)}}],"nextBefore":null}"""
            : AbookLinkTestSite.Release(113362, subject, "Jim Ross", title,
                """{"narrator":"Ann Reader","format":"MP3","duration":"10h 0m","sizeBytes":290000000,"description":"Text","coverUrl":null}""")));

        var result = Assert.Single(await CreateProvider(site).SearchAsync(_indexer, "Hawk Justice Jim Ross"));

        Assert.Equal(subject, result.Title);
        Assert.Equal(290000000, result.Size);
        Assert.Equal("MP3 64kbps", result.Quality);
        Assert.Equal("Ann Reader", result.Narrator);
        Assert.Equal("Usenet", result.DownloadType);
        Assert.Equal("https://abook.link/d/113362", result.NzbUrl);
        Assert.Equal(7, result.IndexerId);
        Assert.All(site.Keys, key => Assert.Equal($"Bearer {AbookLinkTestSite.Key}", key));
        Assert.All(site.Requests, request => Assert.StartsWith("GET https://abook.link/api/abook/v1/", request, StringComparison.Ordinal));

        var evidence = result.IdentityEvidence!;
        var wanted = BookMatchContext.From(
            new Audiobook { Title = "Hawk's Justice", Authors = ["Jim Ross"] }, catalog: TestAnnotationCatalog.Current);
        var other = BookMatchContext.From(
            new Audiobook { Title = "Hawk's Revenge", Authors = ["Jim Ross"] }, catalog: TestAnnotationCatalog.Current);
        Assert.True(new BookIdentityMatcher().Evaluate(wanted, evidence).IsConfirmed);
        Assert.False(new BookIdentityMatcher().Evaluate(other, evidence).IsConfirmed);
    }

    [Fact]
    public async Task SearchAsync_NothingFound_AsksAgainWithoutWordsWrittenInDifferentWays()
    {
        var other = AbookLinkTestSite.Release(2, "Someone Else - Poetic Justice", "Someone Else", "Poetic Justice");
        var wanted = AbookLinkTestSite.Release(1, "J. R. Ross - Hawk's Justice", "J. R. Ross", "Hawk's Justice");
        var site = new AbookLinkTestSite(url => AbookLinkTestSite.Json(
            url.EndsWith("&q=Justice", StringComparison.Ordinal) ? $$"""{"items":[{{other}},{{wanted}}]}"""
            : url.Contains("/books?", StringComparison.Ordinal) ? """{"items":[]}"""
            : url.EndsWith("/1", StringComparison.Ordinal) ? wanted : other));

        var results = await CreateProvider(site).SearchAsync(_indexer, "Hawks Justice JR Ross");

        Assert.EndsWith("&q=Hawks%20Justice%20JR%20Ross", site.Requests[0], StringComparison.Ordinal);
        Assert.Equal(["J. R. Ross - Hawk's Justice", "Someone Else - Poetic Justice"], results.Select(result => result.Title));
    }

    [Fact]
    public async Task SearchAsync_DetailsRefused_StillReturnsTheReleases()
    {
        var items = string.Join(',', Enumerable.Range(1, 12)
            .Select(id => AbookLinkTestSite.Release(id, $"Jim Ross - Book {id}", "Jim Ross", $"Book {id}")));
        var site = new AbookLinkTestSite(url => url.Contains("/books?", StringComparison.Ordinal)
            ? AbookLinkTestSite.Json($$"""{"items":[{{items}}]}""")
            : AbookLinkTestSite.Error(HttpStatusCode.TooManyRequests, "rate_pauseed", 30));

        var results = await CreateProvider(site).SearchAsync(_indexer, "Jim Ross");

        Assert.Equal(12, results.Count);
        Assert.Equal(6, site.Requests.Count);
        Assert.All(results, result => Assert.True(string.IsNullOrEmpty(result.Quality)));
    }

    [Fact]
    public async Task SearchAsync_AskedToSlowDown_RestsTheIndexer()
    {
        var site = new AbookLinkTestSite(_ => AbookLinkTestSite.Error(HttpStatusCode.TooManyRequests, "rate_limited", 120));

        var problem = await Assert.ThrowsAsync<IndexerProblemException>(() =>
            CreateProvider(site).SearchAsync(_indexer, "Jim Ross"));

        Assert.True(problem.AskedToSlowDown);
        Assert.Equal(TimeSpan.FromSeconds(120), problem.RetryAfter);
    }

    [Fact]
    public void Pause_AnOutageDoesNotShortenTheUnlockLimit()
    {
        _pause.UnlockLimitReached(TimeSpan.FromHours(3), "The limit is reached");

        _pause.FilesCannotBeFound();

        Assert.Equal("The limit is reached", _pause.Reason);
    }

    [Fact]
    public async Task SearchAsync_ExpiredKey_IsShownOnTheIndexer()
    {
        _indexers.Setup(repository => repository.GetByIdAsync(7, It.IsAny<CancellationToken>())).ReturnsAsync(_indexer);
        var site = new AbookLinkTestSite(_ => AbookLinkTestSite.Error(HttpStatusCode.Unauthorized, "invalid_key"));

        var problem = await Assert.ThrowsAsync<IndexerProblemException>(() =>
            CreateProvider(site).SearchAsync(_indexer, "Jim Ross"));

        Assert.Contains("expired", problem.Message, StringComparison.Ordinal);
        Assert.False(_indexer.LastTestSuccessful);
        Assert.Contains("expired", _indexer.LastTestError, StringComparison.Ordinal);
        _indexers.Verify(repository => repository.UpdateAsync(_indexer, It.IsAny<CancellationToken>()), Times.Once);
    }

    [Fact]
    public async Task SearchAsync_NoUnlocksLeft_AsksNothing()
    {
        var site = new AbookLinkTestSite(_ => AbookLinkTestSite.Json("""{"items":[]}"""));
        _pause.UnlockLimitReached(TimeSpan.FromHours(3), "The limit is reached");

        var problem = await Assert.ThrowsAsync<IndexerProblemException>(() =>
            CreateProvider(site).SearchAsync(_indexer, "Jim Ross"));

        Assert.Equal("The limit is reached", problem.Message);
        Assert.Empty(site.Requests);
    }

    [Theory]
    [InlineData("""{"accountId":"1","scopes":["releases:read","releases:unlock"],"boards":[]}""", null)]
    [InlineData("""{"accountId":"1","scopes":["releases:read"],"boards":[]}""", "Look up and unlock")]
    public async Task FindProblemAsync_ChecksThatTheKeyCanUnlock(string answer, string? expected)
    {
        var site = new AbookLinkTestSite(_ => AbookLinkTestSite.Json(answer));

        var problem = await new AbookLinkClient(site.Clients, new AbookLinkPace(TimeProvider.System)).FindProblemAsync(AbookLinkTestSite.Key);

        Assert.Equal("GET https://abook.link/api/abook/v1/capabilities", Assert.Single(site.Requests));
        if (expected == null)
        {
            Assert.Null(problem);
        }
        else
        {
            Assert.Contains(expected, problem, StringComparison.Ordinal);
        }
    }

    [Fact]
    public async Task FindProblemAsync_WithoutAKey_AsksNothing()
    {
        var site = new AbookLinkTestSite(_ => AbookLinkTestSite.Json("{}"));

        Assert.NotNull(await new AbookLinkClient(site.Clients, new AbookLinkPace(TimeProvider.System)).FindProblemAsync(" "));
        Assert.NotNull(await new AbookLinkClient(site.Clients, new AbookLinkPace(TimeProvider.System)).FindProblemAsync("two words"));
        Assert.Empty(site.Requests);
    }

    private AbookLinkSearchProvider CreateProvider(AbookLinkTestSite site) =>
        new(new AbookLinkClient(site.Clients, new AbookLinkPace(TimeProvider.System)), _pause, _indexers.Object, NullLogger<AbookLinkSearchProvider>.Instance);
}
