using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>Turns abook.link off when going on could cost the user their account. Only the user turns it on again.</summary>
public sealed class AbookLinkSwitch(IIndexerRepository indexers, ILogger<AbookLinkSwitch> logger)
{
    public async Task TurnOffAsync(string reason)
    {
        foreach (var indexer in (await indexers.GetAllAsync())
            .Where(indexer => indexer.IsEnabled && indexer.Implementation == AbookLinkClient.Implementation))
        {
            indexer.IsEnabled = false;
            indexer.LastTestedAt = DateTime.UtcNow;
            indexer.LastTestSuccessful = false;
            indexer.LastTestError = reason;
            indexer.UpdatedAt = DateTime.UtcNow;
            await indexers.UpdateAsync(indexer);
            logger.LogWarning("Turned off the indexer {Name}: {Reason}", LogRedaction.SanitizeText(indexer.Name), reason);
        }
    }
}
