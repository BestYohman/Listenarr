using System.Globalization;
using System.Net;
using System.Net.Http.Json;
using System.Text.Json;
using System.Text.RegularExpressions;
using HtmlAgilityPack;
using Listenarr.Infrastructure.Search.Providers.NzbKing;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>What came of looking for a release's files.</summary>
/// <param name="Nzb">The files, or null.</param>
/// <param name="SearchedFor">What was searched for.</param>
/// <param name="Report">What each site answered, for the user.</param>
/// <param name="Unanswered">The sites that could not be asked, if they may have the files after all.</param>
public sealed record UsenetSearchOutcome(
    NzbDocument? Nzb,
    string SearchedFor,
    string Report,
    string? Unanswered = null);

public interface IUsenetPostFinder
{
    /// <summary>Why it is no use to look for files now, or null.</summary>
    string? ReasonToWait { get; }

    Task<UsenetSearchOutcome> FindAsync(string searchString, long expectedSize, CancellationToken cancellationToken);
}

/// <summary>Asks the Usenet search sites, as a person would with the string from a release.</summary>
public sealed partial class UsenetPostFinder(
    IHttpClientFactory clients,
    NzbKingClient nzbKing,
    AbookLinkErrand errand,
    ILogger<UsenetPostFinder> logger) : IUsenetPostFinder
{
    public const string HttpClientName = "usenet-search";
    private const int MostDownloads = 3;
    private const double GoodEnough = 0.98;

    private sealed record Post(string Url, long Size, bool Complete);

    private sealed record Site(
        string Name,
        int MostDownloads,
        Func<string, CancellationToken, Task<List<Post>>> Search,
        Func<string, CancellationToken, Task<byte[]>> Download);

    public string? ReasonToWait => nzbKing.IsSetUp ? nzbKing.ReasonToWait : null;

    public async Task<UsenetSearchOutcome> FindAsync(
        string searchString,
        long expectedSize,
        CancellationToken cancellationToken)
    {
        var wanted = UsenetSearchString.Clean(searchString);
        var unanswered = new List<string>();
        var report = new List<string>();
        var answered = false;
        var mayAnswerLater = false;
        NzbDocument? best = null;
        using var client = clients.CreateClient(HttpClientName);
        foreach (var site in Sites(client))
        {
            var found = 0;
            try
            {
                var posts = (await site.Search(wanted, cancellationToken))
                    .DistinctBy(post => post.Url)
                    .OrderByDescending(post => post.Complete)
                    .ThenByDescending(post => post.Size)
                    .ToList();
                found = posts.Count;
                logger.LogInformation("{Site} has {Count} posts for the release", site.Name, found);
                var problems = new List<string>();
                foreach (var post in posts.Take(site.MostDownloads))
                {
                    await errand.PauseAsync(AbookLinkStep.DownloadFiles, cancellationToken);
                    var nzb = NzbDocument.TryRead(await site.Download(post.Url, cancellationToken));
                    var problem = nzb == null ? "no list of files" : nzb.FindProblem(wanted, expectedSize);
                    // Not the subject: it holds the search string.
                    logger.LogInformation(
                        "{Site} lists {Files} files of {Size} MB, {Completeness:P0} complete. Usable: {Usable}",
                        site.Name, nzb?.FileTotal ?? 0, (nzb?.Size ?? 0) >> 20, nzb?.Completeness ?? 0, problem == null);
                    if (problem != null)
                    {
                        problems.Add(problem);
                    }
                    else if (nzb!.Completeness > (best?.Completeness ?? 0))
                    {
                        best = nzb;
                    }
                }

                answered = true;
                report.Add(found == 0
                    ? $"{site.Name}: nothing found."
                    : $"{site.Name}: {found} found, not usable: {string.Join("; ", problems)}.");
            }
            catch (Exception exception) when (
                exception is HttpRequestException or JsonException or NzbKingException
                || exception is OperationCanceledException && !cancellationToken.IsCancellationRequested)
            {
                // The address holds the search string, so only the kind of failure is logged.
                logger.LogWarning("{Site} could not be searched: {Failure} {Status}",
                    site.Name, exception.GetType().Name, (exception as HttpRequestException)?.StatusCode);
                unanswered.Add(site.Name);
                report.Add(exception is NzbKingException ? $"{site.Name}: {exception.Message}" : $"{site.Name}: could not be searched.");
                // A site that turns apps away does so every time. Waiting for it would keep the book on this release.
                // One that has the files but did not hand them over is asked again.
                mayAnswerLater |= found > 0 || (exception as HttpRequestException)?.StatusCode
                    is not (HttpStatusCode.Unauthorized or HttpStatusCode.Forbidden);
            }

            if (best?.Completeness >= GoodEnough)
            {
                break;
            }
        }

        // Recovery files can make up for some of what is missing, so the best there is gets its chance.
        return new UsenetSearchOutcome(
            best,
            wanted,
            string.Join(' ', report),
            best != null || answered && !mayAnswerLater ? null : string.Join(" and ", unanswered));
    }

    /// <summary>
    /// The ones that anyone may ask come first, since NZBKing only lends out a few searches a day. A release that they did
    /// not have before is the other way round.
    /// </summary>
    private IEnumerable<Site> Sites(HttpClient client)
    {
        Task<byte[]> Download(string url, CancellationToken token) => client.GetByteArrayAsync(url, token);
        Site[] open =
        [
            new("NZBIndex", MostDownloads, (words, token) => SearchNzbIndexAsync(client, words, token), Download),
            new("Binsearch", MostDownloads, (words, token) => SearchBinsearchAsync(client, words, token), Download)
        ];
        if (!nzbKing.IsSetUp)
        {
            return open;
        }

        var own = new Site(
            "NZBKing",
            NzbKingClient.MostDownloadsForARelease,
            async (words, token) => [.. (await nzbKing.SearchAsync(words, token))
                .Select(post => new Post(post.Id, post.Size, Complete: false))],
            nzbKing.DownloadAsync);
        return errand.NzbKingFirst ? open.Prepend(own) : open.Append(own);
    }

    private static async Task<List<Post>> SearchNzbIndexAsync(
        HttpClient client,
        string searchString,
        CancellationToken cancellationToken)
    {
        var answer = await client.GetFromJsonAsync<NzbIndexAnswer>(
            $"https://nzbindex.com/api/search?max=25&sort=sizedesc&q={Uri.EscapeDataString(searchString)}",
            cancellationToken);
        if (answer?.Data?.Content == null || answer.Error)
        {
            throw new JsonException("NZBIndex gave no list.");
        }

        return [.. answer.Data.Content
            .Where(post => Guid.TryParse(post.Id, out _))
            .Select(post => new Post($"https://nzbindex.com/api/download/{post.Id}.nzb", post.Size, post.Complete))];
    }

    private static async Task<List<Post>> SearchBinsearchAsync(
        HttpClient client,
        string searchString,
        CancellationToken cancellationToken)
    {
        var page = new HtmlDocument();
        page.LoadHtml(await client.GetStringAsync(
            $"https://binsearch.info/search?q={Uri.EscapeDataString(searchString)}", cancellationToken));
        var posts = new List<Post>();
        foreach (var link in page.DocumentNode.SelectNodes("//a[contains(@href, '/details/')]") ?? Enumerable.Empty<HtmlNode>())
        {
            var id = DetailsId().Match(link.GetAttributeValue("href", string.Empty));
            if (id.Success)
            {
                var row = link.Ancestors("tr").FirstOrDefault() ?? link.ParentNode?.ParentNode ?? link;
                posts.Add(new Post(
                    $"https://binsearch.info/nzb?mode=files&{id.Groups[1].Value}=on&name=release.nzb",
                    ReadSize(HtmlEntity.DeEntitize(row.InnerText)),
                    Complete: false));
            }
        }

        // Its search box is on every page of results. Without it this is something else, such as a check for robots.
        return posts.Count > 0 || page.DocumentNode.SelectSingleNode("//input[@name='q']") != null
            ? posts
            : throw new JsonException("Binsearch gave no list.");
    }

    internal static long ReadSize(string text)
    {
        // A file name can hold a size as well; the site's own comes after it.
        if (SizeText().Matches(text) is not { Count: > 0 } sizes)
        {
            return 0;
        }

        var unit = sizes[^1].Groups[2].Value.ToUpperInvariant() switch
        {
            "K" => 1L << 10,
            "M" => 1L << 20,
            "G" => 1L << 30,
            _ => 1L << 40
        };
        return (long)(double.Parse(sizes[^1].Groups[1].ValueSpan, CultureInfo.InvariantCulture) * unit);
    }

    [GeneratedRegex(@"/details/([A-Za-z0-9+_%=-]{8,100})(?:[?#].*)?$")]
    private static partial Regex DetailsId();

    [GeneratedRegex(@"(\d{1,6}(?:\.\d{1,3})?)\s?([KMGT])i?B", RegexOptions.IgnoreCase)]
    private static partial Regex SizeText();

    private sealed record NzbIndexAnswer(NzbIndexData? Data, bool Error);

    private sealed record NzbIndexData(List<NzbIndexPost>? Content);

    private sealed record NzbIndexPost(string? Id, long Size, bool Complete);
}
