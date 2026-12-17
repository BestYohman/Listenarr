using System.Globalization;
using System.Net;
using System.Net.Http.Json;
using System.Text.Json;
using System.Text.RegularExpressions;
using HtmlAgilityPack;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

public interface IUsenetPostFinder
{
    /// <summary>
    /// Finds the posts with a search string, or null when none are complete. Throws when a site that might have
    /// them could not be asked.
    /// </summary>
    Task<NzbDocument?> FindAsync(string searchString, long expectedSize, CancellationToken cancellationToken);
}

/// <summary>Asks the public Usenet search sites, as a person would with the string from a release.</summary>
public sealed partial class UsenetPostFinder(
    IHttpClientFactory clients,
    ILogger<UsenetPostFinder> logger) : IUsenetPostFinder
{
    public const string HttpClientName = "usenet-search";
    private const int MostDownloads = 3;
    private const double GoodEnough = 0.98;

    private sealed record Post(string Url, long Size, bool Complete);

    public async Task<NzbDocument?> FindAsync(
        string searchString,
        long expectedSize,
        CancellationToken cancellationToken)
    {
        (string Name, Func<HttpClient, string, CancellationToken, Task<List<Post>>> Search)[] sites =
            [("NZBIndex", SearchNzbIndexAsync), ("Binsearch", SearchBinsearchAsync)];
        var failed = new List<string>();
        var answered = false;
        var mayAnswerLater = false;
        NzbDocument? best = null;
        using var client = clients.CreateClient(HttpClientName);
        foreach (var (name, search) in sites)
        {
            var found = 0;
            try
            {
                var posts = (await search(client, searchString, cancellationToken))
                    .DistinctBy(post => post.Url)
                    .OrderByDescending(post => post.Complete)
                    .ThenByDescending(post => post.Size)
                    .ToList();
                found = posts.Count;
                logger.LogInformation("{Site} has {Count} posts for the release", name, found);
                foreach (var post in posts.Take(MostDownloads))
                {
                    var nzb = NzbDocument.TryRead(await client.GetByteArrayAsync(post.Url, cancellationToken));
                    var holds = nzb?.Holds(searchString, expectedSize) == true;
                    // Not the subject: it holds the search string.
                    logger.LogInformation(
                        "{Site} lists {Files} files of {Size} MB, {Completeness:P0} complete. Usable: {Usable}",
                        name, nzb?.FileTotal ?? 0, (nzb?.Size ?? 0) >> 20, nzb?.Completeness ?? 0, holds);
                    if (holds && nzb!.Completeness > (best?.Completeness ?? 0))
                    {
                        best = nzb;
                    }
                }

                answered = true;
            }
            catch (Exception exception) when (
                exception is HttpRequestException or JsonException
                || exception is OperationCanceledException && !cancellationToken.IsCancellationRequested)
            {
                // The address holds the search string, so only the kind of failure is logged.
                logger.LogWarning("{Site} could not be searched: {Failure} {Status}",
                    name, exception.GetType().Name, (exception as HttpRequestException)?.StatusCode);
                failed.Add(name);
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
        return best ?? (answered && !mayAnswerLater
            ? null
            : throw new DownloadClientSubmissionException(
                $"The release was unlocked, but {string.Join(" and ", failed)} could not be searched for its files. Try again later."));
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

    private static long ReadSize(string text)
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
