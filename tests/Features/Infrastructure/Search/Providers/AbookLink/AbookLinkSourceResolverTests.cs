using System.Net;
using System.Text;
using Listenarr.Infrastructure.Search.Providers.AbookLink;
using Listenarr.Infrastructure.Search.Providers.NzbKing;
using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Infrastructure.Search.Providers.AbookLink;

[Trait("Name", nameof(AbookLinkSourceResolverTests))]
[Trait("Category", "Downloads")]
public sealed class AbookLinkSourceResolverTests : BaseTests
{
    private const string SearchString = "Qx7-Secret.String_42";
    private const string Password = "p&ss<word>";
    private const string PostId = "0b7a6c1e-6a5c-4a37-9d53-5d4f1f0f5a11";
    private const string NzbIndexSearch = "https://nzbindex.com/api/search";
    private const string BinsearchSearch = "https://binsearch.info/search";

    private readonly List<string> _log = [];
    private readonly AbookLinkBudget _budget = AbookLinkTestSite.Budget();
    private readonly AbookLinkNotFoundList _notFound = AbookLinkTestSite.NotFound();
    private readonly List<TimeSpan> _pauses = [];
    private readonly AbookLinkErrand _errand;
    private NzbKingClient? _nzbKing;
    private readonly Mock<IIndexerRepository> _indexers = new();
    private readonly Indexer _indexer = new IndexerBuilder()
        .WithId(7).WithImplementation("AbookLink").WithApiKey(AbookLinkTestSite.Key).Build();

    public AbookLinkSourceResolverTests() => _errand = AbookLinkTestSite.Errand(_pauses);

    [Fact]
    public async Task ResolveAsync_UnlocksFindsTheFilesAndPassesThePasswordOn()
    {
        var site = CreateSite(nzbIndex: NzbIndexAnswer(), download: Nzb(SearchString));

        var prepared = Assert.IsType<PreparedUsenetSubmission>(
            await CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None));

        var nzb = Encoding.UTF8.GetString(prepared.NzbBytes);
        Assert.Contains("<meta type=\"password\">p&amp;ss&lt;word&gt;</meta>", nzb, StringComparison.Ordinal);
        Assert.Contains("segment-1@example", nzb, StringComparison.Ordinal);
        Assert.DoesNotContain("xmlns=\"\"", nzb, StringComparison.Ordinal);
        Assert.Equal("Jim Ross - Hawk_ Justice.nzb", prepared.FileName);
        Assert.Equal("POST https://abook.link/api/abook/v1/books/113362/unlock", site.Requests[0]);
        // The key is for abook.link alone.
        Assert.Equal($"Bearer {AbookLinkTestSite.Key}", site.Keys[0]);
        Assert.All(site.Keys.Skip(1), Assert.Null);
        Assert.DoesNotContain(site.Requests, request => request.Contains("binsearch", StringComparison.Ordinal));
        Assert.NotEmpty(_log);
        Assert.DoesNotContain(_log, line =>
            line.Contains(SearchString, StringComparison.Ordinal)
            || line.Contains("p&ss", StringComparison.Ordinal)
            || line.Contains(AbookLinkTestSite.Key, StringComparison.Ordinal));
    }

    [Fact]
    public async Task ResolveAsync_NotOnTheFirstSite_LooksOnTheSecond()
    {
        var site = CreateSite(
            nzbIndex: """{"data":{"content":[]}}""",
            binsearch: """
                <table><tr><td><a href="/details/YWJjZGVmZ2hpag">Some files</a> size: 280.5 MB, parts</td></tr></table>
                """,
            download: Nzb(SearchString));

        var prepared = await CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None);

        Assert.IsType<PreparedUsenetSubmission>(prepared);
        Assert.Equal(
            "GET https://binsearch.info/nzb?mode=files&YWJjZGVmZ2hpag=on&name=release.nzb", site.Requests[^1]);
    }

    [Theory]
    [InlineData(false, 4, 12)]
    [InlineData(true, 20, 150)]
    public async Task ResolveAsync_WaitsBeforeSearchingAndBeforeDownloading(bool isAutomatic, int shortest, int longest)
    {
        _errand.IsAutomatic = isAutomatic;
        var site = CreateSite(nzbIndex: NzbIndexAnswer(), download: Nzb(SearchString));

        await CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None);

        Assert.Equal(2, _pauses.Count);
        Assert.All(_pauses, pause => Assert.InRange(pause.TotalSeconds, shortest, longest));
    }

    [Theory]
    [InlineData(true, "https://www.nzbking.com/rss/search/")]
    [InlineData(false, NzbIndexSearch)]
    public async Task ResolveAsync_ReleaseTheOthersDidNotHave_IsLookedUpOnNzbKingFirst(bool nzbKingFirst, string expected)
    {
        _errand.NzbKingFirst = nzbKingFirst;
        var site = CreateSite(nzbIndex: NzbIndexAnswer(), download: Nzb(SearchString));
        _nzbKing = site.NzbKing();
        _nzbKing.Save(new NzbKingSettings("feed-key", "me", "word"));

        await CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None);

        Assert.StartsWith($"GET {expected}", site.Requests[1], StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("Something else", 10, 30_000_000)]
    [InlineData(SearchString, 20, 30_000_000)]
    [InlineData(SearchString, 10, 1_000_000)]
    public async Task ResolveAsync_OtherOrIncompleteFiles_AreNotDownloaded(string subject, int parts, long partSize)
    {
        var site = CreateSite(nzbIndex: NzbIndexAnswer(), download: Nzb(subject, parts, partSize));

        await Assert.ThrowsAsync<ReleaseUnavailableException>(() =>
            CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None));
    }

    [Theory]
    [InlineData("Example Name_ABOOK")]
    [InlineData("abook.link - Example Name")]
    [InlineData("abook.ws-Example Name")]
    public async Task ResolveAsync_MarksOfTheSite_AreNotSearchedFor(string searchString)
    {
        var site = CreateSite(nzbIndex: NzbIndexAnswer(), download: Nzb("Example.Name"), searchString: searchString);

        Assert.IsType<PreparedUsenetSubmission>(
            await CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None));

        Assert.EndsWith("&q=Example%20Name", site.Requests[1], StringComparison.Ordinal);
    }

    [Fact]
    public async Task ResolveAsync_NotFound_IsKeptForTheUserButNotLogged()
    {
        var site = CreateSite(nzbIndex: """{"data":{"content":[]}}""", searchString: $"{SearchString}_ABOOK");

        await Assert.ThrowsAsync<ReleaseUnavailableException>(() =>
            CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None));

        var item = Assert.Single(_notFound.Items);
        Assert.Equal("Jim Ross - Hawk: Justice", item.Title);
        Assert.Equal($"{SearchString}_ABOOK", item.SearchString);
        Assert.Equal(SearchString, item.SearchedFor);
        Assert.Equal(Password, item.Password);
        Assert.Contains("NZBIndex: nothing found.", item.Report, StringComparison.Ordinal);
        Assert.DoesNotContain(_log, line => line.Contains(SearchString, StringComparison.Ordinal));

        // It was unlocked already, so trying again does not unlock it a second time.
        site.Requests.Clear();
        await Assert.ThrowsAsync<ReleaseUnavailableException>(() =>
            CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None));
        Assert.DoesNotContain(site.Requests, request => request.Contains("abook.link", StringComparison.Ordinal));
    }

    [Fact]
    public async Task ResolveAsync_ThreeBooksInARowNotFound_TurnsTheIndexerOff()
    {
        var site = CreateSite(nzbIndex: """{"data":{"content":[]}}""");
        var resolver = CreateResolver(site);
        for (var id = 1; id <= 3; id++)
        {
            Assert.True(_indexer.IsEnabled);
            await Assert.ThrowsAsync<ReleaseUnavailableException>(() =>
                resolver.ResolveAsync(Candidate($"https://abook.link/d/{id}"), null, CancellationToken.None));
        }

        Assert.False(_indexer.IsEnabled);
        Assert.Contains("3 unlocked books in a row", _indexer.LastTestError, StringComparison.Ordinal);

        site.Requests.Clear();
        await Assert.ThrowsAnyAsync<DownloadClientSubmissionException>(() =>
            resolver.ResolveAsync(Candidate("https://abook.link/d/4"), null, CancellationToken.None));
        Assert.Empty(site.Requests);
    }

    [Fact]
    public async Task ResolveAsync_SiteDown_IsNotTheFaultOfTheRelease()
    {
        var site = CreateSite(nzbIndex: null);

        var exception = await Assert.ThrowsAnyAsync<DownloadClientSubmissionException>(() =>
            CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None));

        Assert.Contains("NZBIndex", exception.Message, StringComparison.Ordinal);
        Assert.DoesNotContain(SearchString, exception.ToString(), StringComparison.Ordinal);

        // The next book is not unlocked as long as its files cannot be found either.
        site.Requests.Clear();
        await Assert.ThrowsAnyAsync<DownloadClientSubmissionException>(() =>
            CreateResolver(site).ResolveAsync(Candidate("https://abook.link/d/5"), null, CancellationToken.None));
        Assert.Empty(site.Requests);
    }

    [Theory]
    [InlineData("""{"error":true,"errorMessage":"No"}""", "<html><input name='q'></html>")]
    [InlineData("""{"data":{"content":[]}}""", "<html>Checking your browser</html>")]
    public async Task ResolveAsync_AnswerThatIsNoList_DoesNotCountAsNotFound(string nzbIndex, string binsearch)
    {
        var site = CreateSite(nzbIndex, binsearch);

        var exception = await Assert.ThrowsAnyAsync<DownloadClientSubmissionException>(() =>
            CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None));

        Assert.IsNotType<ReleaseUnavailableException>(exception);
    }

    [Fact]
    public void NzbDocument_KnowsHowMuchOfThePostIsListed()
    {
        var part = NzbDocument.TryRead(Encoding.UTF8.GetBytes(Nzb(SearchString).Replace("[1/1]", "[3/4]", StringComparison.Ordinal)))!;
        var recovery = NzbDocument.TryRead(Encoding.UTF8.GetBytes(Nzb(SearchString).Replace(".rar", ".par2", StringComparison.Ordinal)))!;

        Assert.Equal(0.25, part.Completeness);
        Assert.True(part.Holds(SearchString, 0));
        Assert.False(recovery.Holds(SearchString, 0));
        Assert.Equal(1, NzbDocument.TryRead(Encoding.UTF8.GetBytes(Nzb(SearchString)))!.Completeness);
    }

    [Fact]
    public async Task ResolveAsync_OneSiteRefusesApps_TheOtherDecides()
    {
        var site = CreateSite(nzbIndex: null, nzbIndexStatus: HttpStatusCode.Forbidden);

        await Assert.ThrowsAsync<ReleaseUnavailableException>(() =>
            CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None));
    }

    [Fact]
    public async Task ResolveAsync_DailyLimit_IsRemembered()
    {
        var site = new AbookLinkTestSite(_ =>
            AbookLinkTestSite.Error(HttpStatusCode.TooManyRequests, "unlock_limit", 4 * 3600));

        var exception = await Assert.ThrowsAnyAsync<DownloadClientSubmissionException>(() =>
            CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None));

        Assert.Contains("daily limit", exception.Message, StringComparison.Ordinal);
        Assert.Contains("4 hours", exception.Message, StringComparison.Ordinal);
        Assert.Contains("daily limit", _budget.Reason, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData(HttpStatusCode.NotFound, "not_found")]
    [InlineData(HttpStatusCode.Forbidden, "thanks_forbidden")]
    [InlineData(HttpStatusCode.UnprocessableEntity, "no_release")]
    public async Task ResolveAsync_ReleaseThatCannotBeUnlocked_IsUnavailable(HttpStatusCode status, string code)
    {
        var site = new AbookLinkTestSite(_ => AbookLinkTestSite.Error(status, code));

        await Assert.ThrowsAsync<ReleaseUnavailableException>(() =>
            CreateResolver(site).ResolveAsync(Candidate(), null, CancellationToken.None));
        Assert.Null(_budget.Reason);
    }

    [Theory]
    [InlineData("https://abook.link.example.com/d/113362")]
    [InlineData("https://example.com/d/113362")]
    public async Task ResolveAsync_AddressOfAnotherSite_IsRefused(string page)
    {
        var site = CreateSite(nzbIndex: NzbIndexAnswer());

        await Assert.ThrowsAnyAsync<DownloadClientSubmissionException>(() =>
            CreateResolver(site).ResolveAsync(Candidate(page), null, CancellationToken.None));
        Assert.Empty(site.Requests);
    }

    [Fact]
    public void CanResolve_OnlyItsOwnReleases()
    {
        var resolver = CreateResolver(CreateSite(nzbIndex: null));

        Assert.True(resolver.CanResolve(Candidate()));
        Assert.False(resolver.CanResolve(Candidate() with
        {
            SourceDescriptor = Candidate().SourceDescriptor with { IndexerImplementation = "Newznab" }
        }));
    }

    private static AbookLinkTestSite CreateSite(
        string? nzbIndex,
        string binsearch = "<html><input name='q'></html>",
        string download = "",
        HttpStatusCode nzbIndexStatus = HttpStatusCode.ServiceUnavailable,
        string searchString = SearchString) =>
        new(url => url switch
        {
            _ when url.StartsWith(AbookLinkClient.SiteUrl, StringComparison.Ordinal) => AbookLinkTestSite.Json(
                System.Text.Json.JsonSerializer.Serialize(new
                {
                    discussionId = "113362",
                    postId = "5",
                    searchString,
                    password = Password,
                    thanked = true
                })),
            _ when url.StartsWith(NzbIndexSearch, StringComparison.Ordinal) => nzbIndex == null
                ? new HttpResponseMessage(nzbIndexStatus)
                : AbookLinkTestSite.Json(nzbIndex),
            _ when url.StartsWith(BinsearchSearch, StringComparison.Ordinal) => AbookLinkTestSite.Json(binsearch),
            _ => AbookLinkTestSite.Json(download)
        });

    private static string NzbIndexAnswer() =>
        $$"""{"data":{"content":[{"id":"{{PostId}}","name":"x","size":300000000,"fileCount":1,"complete":true}]},"error":false}""";

    /// <summary>Ten parts are there; <paramref name="parts"/> is how many the subject says there should be.</summary>
    private static string Nzb(string subject, int parts = 10, long partSize = 30_000_000) =>
        $"""
        <?xml version="1.0" encoding="UTF-8"?>
        <!DOCTYPE nzb PUBLIC "-//newzBin//DTD NZB 1.1//EN" "http://www.newzbin.com/DTD/nzb/nzb-1.1.dtd">
        <nzb xmlns="http://www.newzbin.com/DTD/2003/nzb">
          <file poster="someone" date="1765900000" subject="[1/1] - &quot;{subject}.rar&quot; yEnc (1/{parts})">
            <groups><group>alt.binaries.example</group></groups>
            <segments>{string.Concat(Enumerable.Range(1, 10).Select(number =>
                $"<segment bytes=\"{partSize}\" number=\"{number}\">segment-{number}@example</segment>"))}</segments>
          </file>
        </nzb>
        """;

    private static TrustedDownloadCandidate Candidate(string page = "https://abook.link/d/113362") => new(
        "abook-link-113362", "Jim Ross - Hawk: Justice", "Jim Ross", "Justice", "abook.link", "MP3 64kbps", null,
        290_000_000, null,
        new DownloadSourceDescriptor(7, "AbookLink", DownloadProtocol.Usenet,
            [new DownloadSourceLocator(DownloadSourceLocatorKind.NzbUrl, page)]));

    private AbookLinkSourceResolver CreateResolver(AbookLinkTestSite site)
    {
        _indexers.Setup(repository => repository.GetByIdAsync(7, It.IsAny<CancellationToken>())).ReturnsAsync(_indexer);
        _indexers.Setup(repository => repository.GetAllAsync(It.IsAny<CancellationToken>())).ReturnsAsync([_indexer]);
        return new AbookLinkSourceResolver(
            site.Client(_budget, _indexers.Object),
            _budget,
            new AbookLinkSwitch(_indexers.Object, new ListLogger<AbookLinkSwitch>(_log)),
            _notFound,
            new UsenetPostFinder(site.Clients, _nzbKing ?? site.NzbKing(), _errand, new ListLogger<UsenetPostFinder>(_log)),
            _errand,
            _indexers.Object,
            new ListLogger<AbookLinkSourceResolver>(_log));
    }

    private sealed class ListLogger<T>(List<string> lines) : ILogger<T>
    {
        public IDisposable? BeginScope<TState>(TState state) where TState : notnull => null;

        public bool IsEnabled(LogLevel logLevel) => true;

        public void Log<TState>(
            LogLevel logLevel, EventId eventId, TState state, Exception? exception,
            Func<TState, Exception?, string> formatter) =>
            lines.Add(formatter(state, exception) + exception);
    }
}
