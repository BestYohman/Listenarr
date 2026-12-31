using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>
/// Searches the catalogue of abook.link. Nothing is unlocked here; that happens in
/// <see cref="AbookLinkSourceResolver"/> once a release has been chosen.
/// </summary>
public sealed class AbookLinkSearchProvider(
    AbookLinkCatalogue catalogue,
    AbookLinkBudget budget,
    ILogger<AbookLinkSearchProvider> logger) : IIndexerSearchProvider
{
    // Size and length are only on a release's own page, and each page counts toward the limit for lookups.
    private const int MostDetails = 2;

    public string IndexerType => AbookLinkClient.Implementation;

    public async Task<List<IndexerSearchResult>> SearchAsync(
        Indexer indexer,
        string query,
        string? category = null,
        SearchRequest? request = null)
    {
        if (budget.Reason is { } reason)
        {
            // A release from here would be chosen over one that can be had now, and then fail.
            throw new IndexerProblemException(reason);
        }

        try
        {
            var found = await catalogue.FindAsync(indexer, query, CancellationToken.None);
            // Every title has all the words asked for, so the shortest ones have the least besides them.
            found = [.. found.OrderByDescending(release => Matches(release, query))
                .ThenBy(release => release.Subject?.Length ?? int.MaxValue)];
            var detailed = new List<AbookLinkRelease>();
            foreach (var release in found.Take(MostDetails))
            {
                detailed.Add(await catalogue.AddDetailsAsync(indexer, release, CancellationToken.None));
            }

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
            // Asked to wait: rest the indexer like any other that says "slow down", rather than asking per book.
            if (exception.Problem is AbookLinkProblem.TooManyRequests or AbookLinkProblem.UnlockLimit)
            {
                throw IndexerProblemException.SlowDown(exception.Message, exception.RetryAfter);
            }

            throw new IndexerProblemException(exception.Message, exception);
        }
    }

    private static int Matches(AbookLinkRelease release, string query) =>
        query.Split(' ', StringSplitOptions.RemoveEmptyEntries).Count(word =>
            AbookLinkCatalogue.Letters(release.Subject).Contains(AbookLinkCatalogue.Letters(word), StringComparison.OrdinalIgnoreCase));
}
