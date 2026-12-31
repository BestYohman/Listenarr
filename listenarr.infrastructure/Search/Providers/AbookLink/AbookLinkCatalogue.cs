using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>Finds releases in the catalogue of abook.link with as few requests as possible.</summary>
public sealed class AbookLinkCatalogue(
    AbookLinkClient client,
    AbookLinkErrand errand,
    ILogger<AbookLinkCatalogue> logger)
{
    public async Task<IReadOnlyList<AbookLinkRelease>> FindAsync(
        Indexer indexer,
        string query,
        CancellationToken cancellationToken)
    {
        var words = query.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var found = await client.SearchAsync(indexer.ApiKey, string.Join(' ', words), cancellationToken);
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

        await PauseAsync(AbookLinkStep.SearchAgain, cancellationToken);
        return await client.SearchAsync(indexer.ApiKey, string.Join(' ', reliable), cancellationToken);
    }

    /// <summary>
    /// Reads size and length, which are only on a release's own page. A release without them is still useful, so a
    /// failure does not lose it.
    /// </summary>
    public async Task<AbookLinkRelease> AddDetailsAsync(
        Indexer indexer,
        AbookLinkRelease release,
        CancellationToken cancellationToken)
    {
        if (!long.TryParse(release.Id, out var id))
        {
            return release;
        }

        await PauseAsync(AbookLinkStep.OpenPage, cancellationToken);
        try
        {
            var page = await client.GetAsync(indexer.ApiKey, id, cancellationToken);
            return release with { Book = page.Book ?? release.Book, Details = page.Details };
        }
        catch (AbookLinkException exception)
        {
            logger.LogDebug("Could not read the details of release {Release}: {Problem}", id, exception.Message);
            return release;
        }
    }

    // Somebody who searches by hand is waiting for the list, and has to choose from it anyway.
    private Task PauseAsync(AbookLinkStep step, CancellationToken cancellationToken) =>
        errand.IsAutomatic ? errand.PauseAsync(step, cancellationToken) : Task.CompletedTask;

    internal static string Letters(string? text) => string.Concat((text ?? string.Empty).Where(char.IsLetterOrDigit));
}
