using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>
/// Searches the catalogue of abook.link. Nothing is unlocked here; that happens in
/// <see cref="AbookLinkSourceResolver"/> once a release has been chosen.
/// </summary>
public sealed class AbookLinkSearchProvider(
    AbookLinkClient client,
    AbookLinkUnlockLimit unlockLimit,
    IIndexerRepository indexers,
    ILogger<AbookLinkSearchProvider> logger) : IIndexerSearchProvider
{
    // Size and length are only on a release's own page, and the site allows 60 requests a minute.
    private const int MostDetails = 5;

    public string IndexerType => AbookLinkClient.Implementation;

    public async Task<List<IndexerSearchResult>> SearchAsync(
        Indexer indexer,
        string query,
        string? category = null,
        SearchRequest? request = null)
    {
        if (unlockLimit.IsReached)
        {
            // A release from here would be chosen over one that can be had now, and then fail.
            logger.LogInformation("Skipping {Indexer}: its daily limit for unlocking books has been reached",
                LogRedaction.SanitizeText(indexer.Name));
            return [];
        }

        try
        {
            var found = await FindAsync(indexer, query);
            // The site can take seconds for each answer, so the pages are read side by side.
            var detailed = await Task.WhenAll(
                found.Take(MostDetails).Select(release => AddDetailsAsync(indexer, release)));
            var results = detailed.Concat(found.Skip(MostDetails))
                .Select(release => AbookLinkResultMapper.Map(release, indexer))
                .OfType<IndexerSearchResult>()
                .ToList();
            logger.LogInformation("{Indexer} returned {Count} results",
                LogRedaction.SanitizeText(indexer.Name), results.Count);
            return results;
        }
        catch (AbookLinkException exception)
        {
            logger.LogWarning("Could not search {Indexer}: {Problem}",
                LogRedaction.SanitizeText(indexer.Name), exception.Message);
            if (exception.Problem == AbookLinkProblem.KeyRefused)
            {
                await ShowProblemAsync(indexer.Id, exception.Message);
            }

            return [];
        }
    }

    private async Task<IReadOnlyList<AbookLinkRelease>> FindAsync(Indexer indexer, string query)
    {
        var words = query.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var found = await client.SearchAsync(indexer.ApiKey, string.Join(' ', words), CancellationToken.None);
        if (found.Count > 0)
        {
            return found;
        }

        // Every word has to be in the title of the thread. "Hawks" does not find "Hawk's", and "ST Ashman"
        // does not find "S. T. Ashman", so ask again without the words that are written in different ways.
        // The results are still compared with the book afterwards.
        var reliable = words
            .Where(word => Letters(word).Length > 2 && !word.EndsWith('s') && !word.EndsWith('S'))
            .ToArray();
        if (reliable.Length == words.Length || !reliable.Any(word => word.Length > 3))
        {
            return found;
        }

        // Fewer words find more books, and only the first ones get their size looked up.
        return [.. (await client.SearchAsync(indexer.ApiKey, string.Join(' ', reliable), CancellationToken.None))
            .OrderByDescending(release => words.Count(word =>
                Letters(release.Subject).Contains(Letters(word), StringComparison.OrdinalIgnoreCase)))];
    }

    private static string Letters(string? text) => string.Concat((text ?? string.Empty).Where(char.IsLetterOrDigit));

    /// <summary>A release without its details is still useful, so a failure does not lose it.</summary>
    private async Task<AbookLinkRelease> AddDetailsAsync(Indexer indexer, AbookLinkRelease release)
    {
        if (!long.TryParse(release.Id, out var id))
        {
            return release;
        }

        try
        {
            var page = await client.GetAsync(indexer.ApiKey, id, CancellationToken.None);
            return release with { Book = page.Book ?? release.Book, Details = page.Details };
        }
        catch (AbookLinkException exception)
        {
            logger.LogDebug("Could not read the details of release {Release}: {Problem}", id, exception.Message);
            return release;
        }
    }

    /// <summary>Keys expire, so the list of indexers says so instead of only the log.</summary>
    private async Task ShowProblemAsync(int indexerId, string problem)
    {
        var stored = await indexers.GetByIdAsync(indexerId);
        if (stored != null && stored.LastTestError != problem)
        {
            stored.LastTestedAt = DateTime.UtcNow;
            stored.LastTestSuccessful = false;
            stored.LastTestError = problem;
            await indexers.UpdateAsync(stored);
        }
    }
}
