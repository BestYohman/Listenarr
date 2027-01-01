using System.Net;
using System.Text.Json;
using HtmlAgilityPack;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.NzbKing;

/// <summary>NZBKing did not do what was asked. The message is meant for the user.</summary>
public sealed class NzbKingException(string message, Exception? innerException = null) : Exception(message, innerException);

/// <summary>
/// Uses the user's own NZBKing account the way the site offers it to apps: its search feed with a key, and NZB downloads
/// while signed in. The feed takes one search from the key each time, gives one back every hour, and deletes a key that
/// runs out. The site was taken down for a while because of scrapers, so Listenarr stays far below what is allowed, and
/// never answers a check for robots.
/// </summary>
public sealed class NzbKingClient(
    IHttpClientFactory clients,
    NzbKingStore store,
    TimeProvider clock,
    ILogger<NzbKingClient> logger) : INzbKingAccount
{
    public const string HttpClientName = "nzbking";
    public const int MostSearches = 100;

    /// <summary>The key gets one search back every hour, so this can never use it up.</summary>
    public const int MostSearchesADay = 24;
    public const int MostDownloadsForARelease = 2;

    /// <summary>One for each book that abook.link unlocks, and a few second tries.</summary>
    public const int MostDownloadsADay = 30;

    private const string Host = "nzbking.com";
    private const string Site = $"https://{Host}";
    private const string FeedHost = $"www.{Host}";
    private const string FeedUrl = $"https://{FeedHost}/rss/search/";
    private const string CookieName = "__Host-nzbking";
    private static readonly TimeSpan Day = TimeSpan.FromHours(24);
    private static readonly TimeSpan ShortWait = TimeSpan.FromMinutes(30);
    private static readonly TimeSpan LongWait = TimeSpan.FromHours(6);

    // A session is shared, and two downloads must not both sign in.
    private readonly SemaphoreSlim _signIn = new(1, 1);

    public bool IsSetUp => store.State.IsSetUp;

    /// <summary>Why NZBKing cannot be asked for another release at the moment, or null.</summary>
    public string? ReasonToWait
    {
        get
        {
            var state = store.State;
            return state.KeyRefused ? "NZBKing no longer accepts your feed key. Make a new one there and enter it in Settings, Indexers."
                : Recent(state.Searched) >= MostSearchesADay
                    ? $"Listenarr searches NZBKing at most {MostSearchesADay} times a day, so that your key never runs out. Try again later."
                : ReasonNotToDownload;
        }
    }

    // Apart from the searches: what the last one of the day found can still be fetched.
    private string? ReasonNotToDownload
    {
        get
        {
            var state = store.State;
            return state.SignInRefused ? "NZBKing did not accept your name and password. Enter them again in Settings, Indexers."
                : state.PausedUntil > clock.GetUtcNow() ? state.PausedBecause
                : Recent(state.Downloads) >= MostDownloadsADay
                    ? $"Listenarr gets at most {MostDownloadsADay} NZB files a day from NZBKing. Try again later."
                : null;
        }
    }

    public NzbKingStatus Status
    {
        get
        {
            var state = store.State;
            var now = clock.GetUtcNow();
            return new NzbKingStatus(
                state.FeedKey.Length > 0,
                state.UserName,
                state.Password.Length > 0,
                (int)SearchesLeft(state, now),
                Recent(state.Searched),
                MostSearchesADay,
                Recent(state.Downloads),
                MostDownloadsADay,
                state.IsSetUp ? ReasonToWait : null);
        }
    }

    public void Save(NzbKingSettings settings) => store.Update(state =>
    {
        var key = settings.FeedKey?.Trim() ?? string.Empty;
        var name = settings.UserName?.Trim() ?? string.Empty;
        var isNewKey = key.Length > 0 && key != state.FeedKey;
        var isNewSignIn = name != state.UserName || !string.IsNullOrEmpty(settings.Password) && settings.Password != state.Password;
        return state with
        {
            FeedKey = key.Length > 0 ? key : state.FeedKey,
            Searches = isNewKey ? MostSearches : state.Searches,
            SearchesAt = isNewKey ? null : state.SearchesAt,
            KeyRefused = state.KeyRefused && !isNewKey,
            UserName = name,
            Password = string.IsNullOrEmpty(settings.Password) ? state.Password : settings.Password,
            Cookie = isNewSignIn ? string.Empty : state.Cookie,
            SignInRefused = state.SignInRefused && !isNewSignIn
        };
    });

    public async Task<string?> FindProblemAsync(CancellationToken cancellationToken)
    {
        if (!IsSetUp)
        {
            return "Enter your feed key, name and password first, and save them.";
        }

        if (ReasonToWait is { } reason)
        {
            return reason;
        }

        try
        {
            await SignInAsync(store.State.Cookie, cancellationToken);
            // Any common word will do. This is about whether the answer can be read.
            var feed = await ReadFeedAsync("linux", cancellationToken);
            return feed.Entries == 0 ? "You are signed in, but the feed was empty for a common word. Check the key." : null;
        }
        catch (NzbKingException exception)
        {
            return exception.Message;
        }
        catch (Exception exception) when (exception is HttpRequestException
            || exception is OperationCanceledException && !cancellationToken.IsCancellationRequested)
        {
            return "NZBKing could not be reached. Try again later.";
        }
    }

    public async Task<IReadOnlyList<NzbKingPost>> SearchAsync(string words, CancellationToken cancellationToken)
    {
        ThrowWhen(ReasonToWait);
        return (await ReadFeedAsync(words, cancellationToken)).Posts;
    }

    public async Task<byte[]> DownloadAsync(string id, CancellationToken cancellationToken)
    {
        ThrowWhen(ReasonNotToDownload);
        for (var attempt = 1; ; attempt++)
        {
            var cookie = store.State.Cookie;
            if (cookie.Length == 0)
            {
                cookie = await SignInAsync(cookie, cancellationToken);
            }

            using var response = await SendAsync(
                () => WithCookies(new HttpRequestMessage(HttpMethod.Get, $"{Site}/nzb:{Uri.EscapeDataString(id)}/"), $"{CookieName}={cookie}"),
                cancellationToken);
            if (response.StatusCode == HttpStatusCode.TooManyRequests)
            {
                throw Pause(RetryAfter(response) ?? TimeSpan.FromHours(1), "Your NZBKing allowance is used up for now.");
            }

            KeepCookie(response);
            var content = await response.Content.ReadAsByteArrayAsync(cancellationToken);
            var isPage = response.Content.Headers.ContentType?.MediaType?.Contains("html", StringComparison.OrdinalIgnoreCase) == true;
            var isSignedOut = IsRedirect(response)
                || response.StatusCode is HttpStatusCode.Unauthorized or HttpStatusCode.Forbidden
                || isPage && NzbOf(content) == null;
            if (!isSignedOut)
            {
                response.EnsureSuccessStatusCode();
                var now = clock.GetUtcNow();
                store.Update(state => state with
                {
                    Downloads = [.. state.Downloads.Where(at => now - at < Day), now]
                });
                return content;
            }

            if (attempt == 2)
            {
                // A page instead of the files, although just signed in: most likely a check for robots.
                throw Pause(LongWait, "NZBKing wants something Listenarr may not do for you. Open nzbking.com, sign in, and see what it asks.");
            }

            await SignInAsync(cookie, cancellationToken);
        }
    }

    private async Task<NzbKingFeed> ReadFeedAsync(string words, CancellationToken cancellationToken)
    {
        var key = store.State.FeedKey;
        var now = clock.GetUtcNow();
        store.Update(state => state with
        {
            Searches = Math.Max(0, SearchesLeft(state, now) - 1),
            SearchesAt = now,
            Searched = [.. state.Searched.Where(at => now - at < Day), now]
        });
        using var response = await SendAsync(
            () => new HttpRequestMessage(
                HttpMethod.Get, $"{FeedUrl}?q={Uri.EscapeDataString(words)}&key={Uri.EscapeDataString(key)}"),
            cancellationToken);
        if (response.StatusCode == HttpStatusCode.TooManyRequests)
        {
            // Its way of saying that the key was used up and deleted.
            store.Update(state => state with
            {
                KeyRefused = true
            });
            throw new NzbKingException(ReasonToWait!);
        }

        if (!response.IsSuccessStatusCode)
        {
            throw Pause(ShortWait, $"NZBKing answered the search with an error ({(int)response.StatusCode}).");
        }

        var feed = NzbKingFeed.TryRead(await response.Content.ReadAsStringAsync(cancellationToken));
        logger.LogInformation("The NZBKing feed has {Entries} entries, {Posts} with a post", feed?.Entries ?? -1, feed?.Posts.Count ?? 0);
        return feed == null || feed.Entries > 0 && feed.Posts.Count == 0
            ? throw Pause(ShortWait, "NZBKing gave an answer to the search that Listenarr does not understand.")
            : feed;
    }

    /// <returns>The cookie of the new session.</returns>
    private async Task<string> SignInAsync(string worn, CancellationToken cancellationToken)
    {
        await _signIn.WaitAsync(cancellationToken);
        try
        {
            var state = store.State;
            if (state.Cookie.Length > 0 && state.Cookie != worn)
            {
                return state.Cookie;
            }

            using var page = await SendAsync(() => new HttpRequestMessage(HttpMethod.Get, $"{Site}/signin.html"), cancellationToken);
            ThrowWhenBusy(page);
            var document = new HtmlDocument();
            document.LoadHtml(await page.Content.ReadAsStringAsync(cancellationToken));
            var token = document.DocumentNode.SelectSingleNode("//input[@name='csrfmiddlewaretoken']")?.GetAttributeValue("value", string.Empty);
            if (string.IsNullOrEmpty(token))
            {
                throw Pause(LongWait, "Listenarr does not understand NZBKing's sign-in page. Open nzbking.com and see whether it asks for something.");
            }

            var cookies = string.Join("; ", CookiesOf(page).Select(cookie => $"{cookie.Name}={cookie.Value}"));
            using var answer = await SendAsync(
                () =>
                {
                    var request = WithCookies(new HttpRequestMessage(HttpMethod.Post, $"{Site}/signin/"), cookies);
                    request.Headers.Add("Origin", Site);
                    request.Headers.Referrer = new Uri($"{Site}/signin.html");
                    request.Headers.Add("X-Requested-With", "XMLHttpRequest");
                    request.Content = new MultipartFormDataContent
                    {
                        { new StringContent(token), "csrfmiddlewaretoken" },
                        { new StringContent(string.Empty), "currenturl" },
                        { new StringContent(state.UserName), "user" },
                        { new StringContent(state.Password), "current-password" }
                    };
                    return request;
                },
                cancellationToken);
            ThrowWhenBusy(answer);
            var status = ReadStatus(await answer.Content.ReadAsStringAsync(cancellationToken));
            if (status == 3)
            {
                throw Pause(ShortWait, "Signing in to NZBKing does not work at the moment.");
            }

            if (status is not (0 or 1))
            {
                if (status == null)
                {
                    throw Pause(LongWait, "Listenarr does not understand NZBKing's answer to the sign-in. Open nzbking.com and see whether it asks for something.");
                }

                // Asking again with the same words could lock the account.
                store.Update(current => current with
                {
                    SignInRefused = true
                });
                throw new NzbKingException(ReasonToWait!);
            }

            return KeepCookie(answer)
                ?? throw Pause(LongWait, "NZBKing accepted the sign-in, but started no session.");
        }
        finally
        {
            _signIn.Release();
        }
    }

    private void ThrowWhenBusy(HttpResponseMessage response)
    {
        if (response.StatusCode == HttpStatusCode.TooManyRequests)
        {
            throw Pause(RetryAfter(response) ?? TimeSpan.FromHours(1), "NZBKing asks Listenarr to wait before it signs in again.");
        }

        if (!response.IsSuccessStatusCode)
        {
            throw Pause(ShortWait, $"NZBKing answered the sign-in with an error ({(int)response.StatusCode}).");
        }
    }

    private static void ThrowWhen(string? reason)
    {
        if (reason != null)
        {
            throw new NzbKingException(reason);
        }
    }

    private NzbKingException Pause(TimeSpan wait, string reason)
    {
        var until = clock.GetUtcNow() + (wait > ShortWait ? wait : ShortWait);
        store.Update(state => state with
        {
            PausedUntil = until,
            PausedBecause = reason
        });
        return new NzbKingException(reason);
    }

    /// <summary>Follows a redirect only within the site, since the address can hold the key.</summary>
    private async Task<HttpResponseMessage> SendAsync(Func<HttpRequestMessage> create, CancellationToken cancellationToken)
    {
        using var client = clients.CreateClient(HttpClientName);
        Uri? moved = null;
        for (var hop = 0; ; hop++)
        {
            using var request = create();
            if (moved != null)
            {
                request.RequestUri = moved;
            }

            var response = await client.SendAsync(request, cancellationToken);
            if (hop < 2 && request.Method == HttpMethod.Get && IsRedirect(response)
                && response.Headers.Location is { } location
                && new Uri(request.RequestUri!, location) is { Scheme: "https" } next
                && next.Host is Host or FeedHost
                && !next.AbsolutePath.StartsWith("/signin", StringComparison.OrdinalIgnoreCase)
                // The session belongs to one of the two names only.
                && (next.Host == request.RequestUri!.Host || !request.Headers.Contains("Cookie")))
            {
                moved = next;
                response.Dispose();
                continue;
            }

            return response;
        }
    }

    private string? KeepCookie(HttpResponseMessage response)
    {
        if (CookiesOf(response).FirstOrDefault(cookie => cookie.Name == CookieName).Value is not { Length: > 0 } value)
        {
            return null;
        }

        if (value != store.State.Cookie)
        {
            store.Update(state => state with
            {
                Cookie = value
            });
        }

        return value;
    }

    private static IEnumerable<(string Name, string Value)> CookiesOf(HttpResponseMessage response) =>
        (response.Headers.TryGetValues("Set-Cookie", out var lines) ? lines : [])
            .Select(line => line.Split(';')[0].Split('=', 2))
            .Where(parts => parts.Length == 2)
            .Select(parts => (parts[0].Trim(), parts[1].Trim()));

    private static HttpRequestMessage WithCookies(HttpRequestMessage request, string cookies)
    {
        if (cookies.Length > 0)
        {
            request.Headers.Add("Cookie", cookies);
        }

        return request;
    }

    private static AbookLink.NzbDocument? NzbOf(byte[] content) => AbookLink.NzbDocument.TryRead(content);

    private static bool IsRedirect(HttpResponseMessage response) => (int)response.StatusCode is >= 300 and < 400;

    private static int? ReadStatus(string answer)
    {
        try
        {
            using var document = JsonDocument.Parse(answer);
            return document.RootElement.ValueKind == JsonValueKind.Object
                && document.RootElement.TryGetProperty("status", out var status)
                && status.TryGetInt32(out var number) ? number : null;
        }
        catch (Exception exception) when (exception is JsonException or InvalidOperationException)
        {
            return null;
        }
    }

    private TimeSpan? RetryAfter(HttpResponseMessage response) =>
        response.Headers.RetryAfter?.Delta
        ?? (response.Headers.RetryAfter?.Date is { } date ? date - clock.GetUtcNow() : null);

    private static double SearchesLeft(NzbKingState state, DateTimeOffset now) => Math.Min(
        MostSearches,
        state.Searches + (state.SearchesAt is { } at ? Math.Max(0, (now - at).TotalHours) : 0));

    private int Recent(List<DateTimeOffset> times)
    {
        var now = clock.GetUtcNow();
        return times.Count(at => now - at < Day);
    }
}
