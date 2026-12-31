using System.Net;
using System.Text;
using Listenarr.Infrastructure.Search.Providers.AbookLink;
using Listenarr.Infrastructure.Search.Providers.NzbKing;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.Search.Providers.AbookLink;

/// <summary>Answers for abook.link and the Usenet search sites, and keeps what was asked.</summary>
internal sealed class AbookLinkTestSite(Func<string, HttpResponseMessage> respond) : HttpMessageHandler
{
    public const string Key = "abook_test_key";

    public List<string> Requests { get; } = [];
    public List<string?> Keys { get; } = [];

    public List<HttpRequestMessage> Sent { get; } = [];

    /// <summary>Settings and counts that are only kept in memory.</summary>
    public static AbookLinkBudget Budget(TimeProvider? clock = null) =>
        new(clock ?? TimeProvider.System, null, NullLogger<AbookLinkBudget>.Instance);

    public static AbookLinkNotFoundList NotFound() =>
        new(TimeProvider.System, Mock.Of<ISecretProtector>(), null, NullLogger<AbookLinkNotFoundList>.Instance);

    public NzbKingClient NzbKing(TimeProvider? clock = null) => new(
        Clients,
        new NzbKingStore(Mock.Of<ISecretProtector>(), null, NullLogger<NzbKingStore>.Instance),
        clock ?? TimeProvider.System,
        NullLogger<NzbKingClient>.Instance);

    public AbookLinkClient Client(AbookLinkBudget? budget = null, IIndexerRepository? indexers = null) => new(
        Clients,
        budget ?? Budget(),
        new AbookLinkSwitch(indexers ?? NoIndexers(), NullLogger<AbookLinkSwitch>.Instance));

    /// <summary>Does not wait, but remembers how long it would have.</summary>
    public static AbookLinkErrand Errand(List<TimeSpan>? pauses = null) => new(new AbookLinkPace((pause, _) =>
    {
        pauses?.Add(pause);
        return Task.CompletedTask;
    }));

    public static IIndexerRepository NoIndexers()
    {
        var indexers = new Mock<IIndexerRepository>();
        indexers.Setup(repository => repository.GetAllAsync(It.IsAny<CancellationToken>())).ReturnsAsync([]);
        return indexers.Object;
    }

    public IHttpClientFactory Clients
    {
        get
        {
            var clients = new Mock<IHttpClientFactory>();
            clients.Setup(factory => factory.CreateClient(AbookLinkClient.HttpClientName))
                .Returns(() => new HttpClient(this, disposeHandler: false));
            clients.Setup(factory => factory.CreateClient(UsenetPostFinder.HttpClientName))
                .Returns(() => new HttpClient(this, disposeHandler: false));
            clients.Setup(factory => factory.CreateClient(NzbKingClient.HttpClientName))
                .Returns(() => new HttpClient(this, disposeHandler: false));
            return clients.Object;
        }
    }

    public static HttpResponseMessage Json(string content, HttpStatusCode status = HttpStatusCode.OK) =>
        new(status) { Content = new StringContent(content, Encoding.UTF8, "application/json") };

    public static HttpResponseMessage Error(HttpStatusCode status, string code, int? retryAfter = null)
    {
        var response = Json($$$$"""{"error":{"code":"{{{{code}}}}","message":"From the site","fields":{}}}""", status);
        if (retryAfter is { } seconds)
        {
            response.Headers.RetryAfter = new(TimeSpan.FromSeconds(seconds));
        }

        return response;
    }

    public static string Release(long id, string subject, string author, string title, string? details = null, string? duration = null) => $$"""
        {"id":"{{id}}","url":"https://abook.link/d/{{id}}-a-book","subject":"{{subject}}","createdAt":"2026-12-17T07:53:13+00:00",
        "board":{"slug":"general-fiction-13","name":"General Fiction","child":null},"metadataSource":"structured",
        "book":{"title":"{{title}}","author":"{{author}}","narrator":null,"series":null,"seriesNumber":null,"year":"2026",
        "audiobookCopyright":null,"publisher":null,"duration":{{(duration == null ? "null" : $"\"{duration}\"")}},"abridged":null,"format":"MP3","tags":null,"spotted":false}
        {{(details == null ? string.Empty : $",\"details\":{details}")}} }
        """;

    protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
    {
        var url = request.RequestUri!.AbsoluteUri;
        lock (Requests)
        {
            Requests.Add($"{request.Method} {url}");
            Sent.Add(request);
            Keys.Add(request.Headers.Authorization?.ToString());
        }

        return Task.FromResult(respond(url));
    }
}
