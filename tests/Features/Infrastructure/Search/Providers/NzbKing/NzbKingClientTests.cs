using System.Net;
using System.Text;
using Listenarr.Infrastructure.Search.Providers.NzbKing;
using Listenarr.Tests.Common;
using Listenarr.Tests.Features.Infrastructure.Search.Providers.AbookLink;

namespace Listenarr.Tests.Features.Infrastructure.Search.Providers.NzbKing;

[Trait("Name", nameof(NzbKingClientTests))]
[Trait("Category", "NzbKing")]
public sealed class NzbKingClientTests : BaseTests
{
    private const string Key = "feed-key";
    private const string Password = "a pass word";
    private const string Nzb = "<nzb xmlns=\"http://www.newzbin.com/DTD/2003/nzb\"></nzb>";
    private const string Feed = """
        <?xml version="1.0" encoding="utf-8"?>
        <rss version="2.0"><channel><title>Search</title><link>https://www.nzbking.com/</link>
          <item><title>Example [1/9] yEnc</title><link>https://www.nzbking.com/details:abc123/</link>
            <description>&lt;a href="/nzb:abc123/"&gt;NZB&lt;/a&gt; 301.5 MB</description></item>
          <item><title>Another</title><guid>https://nzbking.com/details:def456</guid>
            <enclosure url="https://nzbking.com/nzb:def456/" length="5000000" type="application/x-nzb" /></item>
        </channel></rss>
        """;

    private readonly AbookLinkBudgetTests.ManualClock _clock = new();
    private string _feed = Feed;
    private HttpStatusCode _feedStatus = HttpStatusCode.OK;
    private string _signIn = """{"status":0}""";
    private int _sessions;
    private int _endedSessions;

    [Fact]
    public async Task SearchAsync_ReadsThePostsAndCountsTheSearch()
    {
        var site = Site();
        var client = SetUp(site);

        var posts = await client.SearchAsync("Example Name", CancellationToken.None);

        Assert.Equal(["abc123", "def456"], posts.Select(post => post.Id));
        Assert.Equal((long)(301.5 * (1 << 20)), posts[0].Size);
        Assert.Equal(5000000, posts[1].Size);
        Assert.Equal($"GET https://www.nzbking.com/rss/search/?q=Example%20Name&key={Key}", Assert.Single(site.Requests));
        Assert.Equal(99, client.Status.SearchesLeft);
        _clock.Pass(TimeSpan.FromHours(1));
        Assert.Equal(100, client.Status.SearchesLeft);
    }

    [Fact]
    public async Task SearchAsync_StopsAtTwentyFourADaySoThatTheKeyNeverRunsOut()
    {
        var site = Site();
        var client = SetUp(site);
        for (var search = 0; search < 24; search++)
        {
            await client.SearchAsync("Example", CancellationToken.None);
        }

        await Assert.ThrowsAsync<NzbKingException>(() => client.SearchAsync("Example", CancellationToken.None));

        Assert.Equal(24, site.Requests.Count);
        Assert.Contains("24 times a day", client.ReasonToWait, StringComparison.Ordinal);
        Assert.Equal(24, client.Status.SearchesToday);

        // What the last search found can still be fetched.
        Assert.Equal(Nzb, Encoding.UTF8.GetString(await client.DownloadAsync("abc123", CancellationToken.None)));

        _clock.Pass(TimeSpan.FromHours(24));
        Assert.Null(client.ReasonToWait);
        Assert.Equal(100, client.Status.SearchesLeft);
    }

    [Fact]
    public async Task SearchAsync_DeletedKey_IsNotUsedAgainUntilThereIsANewOne()
    {
        _feedStatus = HttpStatusCode.TooManyRequests;
        var site = Site();
        var client = SetUp(site);

        await Assert.ThrowsAsync<NzbKingException>(() => client.SearchAsync("Example", CancellationToken.None));
        await Assert.ThrowsAsync<NzbKingException>(() => client.SearchAsync("Example", CancellationToken.None));
        Assert.Single(site.Requests);
        Assert.Contains("feed key", client.Status.Problem, StringComparison.Ordinal);

        client.Save(new NzbKingSettings("another-key", "me", null));
        Assert.Null(client.ReasonToWait);
        Assert.Equal(100, client.Status.SearchesLeft);
    }

    [Theory]
    [InlineData("<html><body>Are you a robot?</body></html>")]
    [InlineData("<rss><channel><item><title>x</title><link>https://nzbking.com/new-kind/1</link></item></channel></rss>")]
    public async Task SearchAsync_AnswerItDoesNotKnow_IsNotTakenForNothingFound(string answer)
    {
        _feed = answer;
        var client = SetUp(Site());

        await Assert.ThrowsAsync<NzbKingException>(() => client.SearchAsync("Example", CancellationToken.None));

        Assert.NotNull(client.ReasonToWait);
    }

    [Fact]
    public async Task DownloadAsync_SignsInOnceAndKeepsTheSession()
    {
        var site = Site();
        var client = SetUp(site);

        Assert.Equal(Nzb, Encoding.UTF8.GetString(await client.DownloadAsync("abc123", CancellationToken.None)));
        await client.DownloadAsync("def456", CancellationToken.None);

        Assert.Equal(
            [
                "GET https://nzbking.com/signin.html",
                "POST https://nzbking.com/signin/",
                "GET https://nzbking.com/nzb:abc123/",
                "GET https://nzbking.com/nzb:def456/"
            ],
            site.Requests);
        Assert.Equal("csrf=c1", Assert.Single(site.Sent[1].Headers.GetValues("Cookie")));
        Assert.Equal("__Host-nzbking=session1", Assert.Single(site.Sent[3].Headers.GetValues("Cookie")));
        Assert.Equal(2, client.Status.DownloadsToday);
    }

    [Fact]
    public async Task DownloadAsync_SessionEnded_SignsInAgain()
    {
        var site = Site();
        var client = SetUp(site);
        await client.DownloadAsync("abc123", CancellationToken.None);
        _endedSessions = 1;

        Assert.Equal(Nzb, Encoding.UTF8.GetString(await client.DownloadAsync("abc123", CancellationToken.None)));

        Assert.Equal(2, _sessions);
    }

    [Fact]
    public async Task DownloadAsync_StillAPageAfterSigningIn_StopsAndSaysSo()
    {
        _endedSessions = 100;
        var site = Site();
        var client = SetUp(site);

        await Assert.ThrowsAsync<NzbKingException>(() => client.DownloadAsync("abc123", CancellationToken.None));
        var asked = site.Requests.Count;
        await Assert.ThrowsAsync<NzbKingException>(() => client.DownloadAsync("abc123", CancellationToken.None));

        Assert.Equal(asked, site.Requests.Count);
        Assert.Contains("Open nzbking.com", client.ReasonToWait, StringComparison.Ordinal);
    }

    [Fact]
    public async Task DownloadAsync_WrongPassword_IsNotTriedAgain()
    {
        _signIn = """{"status":2}""";
        var site = Site();
        var client = SetUp(site);

        await Assert.ThrowsAsync<NzbKingException>(() => client.DownloadAsync("abc123", CancellationToken.None));
        await Assert.ThrowsAsync<NzbKingException>(() => client.DownloadAsync("abc123", CancellationToken.None));

        Assert.Equal(2, site.Requests.Count);
        Assert.Contains("name and password", client.ReasonToWait, StringComparison.Ordinal);
    }

    [Fact]
    public async Task FindProblemAsync_ChecksSignInAndSearch()
    {
        var site = Site();
        Assert.NotNull(await site.NzbKing(_clock).FindProblemAsync(CancellationToken.None));
        Assert.Empty(site.Requests);

        Assert.Null(await SetUp(site).FindProblemAsync(CancellationToken.None));
        Assert.Equal(3, site.Requests.Count);
    }

    [Fact]
    public void Status_HoldsNoSecrets()
    {
        var text = SetUp(Site()).Status.ToString();

        Assert.DoesNotContain(Key, text, StringComparison.Ordinal);
        Assert.DoesNotContain(Password, text, StringComparison.Ordinal);
    }

    private NzbKingClient SetUp(AbookLinkTestSite site)
    {
        var client = site.NzbKing(_clock);
        client.Save(new NzbKingSettings(Key, "me", Password));
        return client;
    }

    private AbookLinkTestSite Site() => new(url =>
    {
        if (url.Contains("/rss/", StringComparison.Ordinal))
        {
            return Text(_feed, "application/rss+xml", _feedStatus);
        }

        if (url.EndsWith("/signin.html", StringComparison.Ordinal))
        {
            var page = Text("<form><input type='hidden' name='csrfmiddlewaretoken' value='t1'></form>", "text/html");
            page.Headers.Add("Set-Cookie", "csrf=c1; Path=/; Secure");
            return page;
        }

        if (url.EndsWith("/signin/", StringComparison.Ordinal))
        {
            var answer = Text(_signIn, "application/json");
            answer.Headers.Add("Set-Cookie", $"__Host-nzbking=session{++_sessions}; Path=/; Secure; HttpOnly");
            return answer;
        }

        return _endedSessions >= _sessions
            ? Text("<html>A free account and sign-in are required.</html>", "text/html")
            : Text(Nzb, "application/x-nzb");
    });

    private static HttpResponseMessage Text(string content, string type, HttpStatusCode status = HttpStatusCode.OK) =>
        new(status) { Content = new StringContent(content, Encoding.UTF8, type) };
}
