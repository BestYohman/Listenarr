using Listenarr.Application.Search.Upgrades;
using Listenarr.Infrastructure.Search.Providers.AbookLink;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.HostedServices.Search;

/// <summary>
/// Looks missing books up at abook.link, one at a time and far apart. The automatic search leaves the site out, because a
/// round over a large library asks for hundreds of books an hour.
/// </summary>
public sealed class AbookLinkLookupProcessor(
    IServiceScopeFactory scopes,
    AbookLinkBudget budget,
    ILogger<AbookLinkLookupProcessor> logger) : IAbookLinkLookupProcessor
{
    // The likeliest release, and one more in case its page shows that it is another edition.
    private const int MostPages = 2;

    private static readonly DownloadStatus[] Unfinished =
    [
        DownloadStatus.Queued, DownloadStatus.Downloading, DownloadStatus.Paused, DownloadStatus.Processing,
        DownloadStatus.Ready, DownloadStatus.Completed, DownloadStatus.ImportPending, DownloadStatus.ImportBlocked
    ];

    public async Task RunCycleAsync(CancellationToken cancellationToken)
    {
        using var scope = scopes.CreateScope();
        var services = scope.ServiceProvider;
        var indexer = (await services.GetRequiredService<IIndexerRepository>().GetEnabledAsync(true, cancellationToken))
            .FirstOrDefault(indexer => indexer.Implementation == AbookLinkClient.Implementation);
        if (string.IsNullOrWhiteSpace(indexer?.ApiKey)
            || !budget.HasRoomForABook
            || services.GetRequiredService<IUsenetPostFinder>().ReasonToWait != null
            || await NextBookAsync(services, cancellationToken) is not { } book)
        {
            return;
        }

        budget.MarkLookedUp(book.Id);
        try
        {
            await LookUpAsync(services, indexer, book, cancellationToken);
        }
        catch (ReleaseUnavailableException exception)
        {
            logger.LogInformation("'{Title}' could not be had from abook.link: {Reason}",
                LogRedaction.SanitizeText(book.Title), exception.Message);
        }
        catch (Exception exception) when (exception is AbookLinkException or DownloadSourceException)
        {
            // Not the book's fault, so it has its turn again.
            budget.MarkLookedUp(book.Id, lookedUp: false);
            logger.LogWarning("Looking up '{Title}' at abook.link was cut short: {Reason}",
                LogRedaction.SanitizeText(book.Title), exception.Message);
        }
    }

    /// <summary>
    /// A monitored book without files that the other indexers have been asked for, and that was not looked up in the last
    /// 30 days. The book added last comes first.
    /// </summary>
    private async Task<Audiobook?> NextBookAsync(IServiceProvider services, CancellationToken cancellationToken)
    {
        var counts = await services.GetRequiredService<IAudiobookFileRepository>().GetCountsByAudiobookIdAsync(cancellationToken);
        var busy = (await services.GetRequiredService<IDownloadRepository>().GetActiveAudiobookIdsAsync(Unfinished)).ToHashSet();
        return (await services.GetRequiredService<IAudiobookRepository>()
                .GetMonitoredAudiobooksForSearchAsync(DateTime.MaxValue, cancellationToken))
            .Where(book => book.LastSearchTime != null
                && book.QualityProfile != null
                && counts.GetValueOrDefault(book.Id) == 0
                && !busy.Contains(book.Id)
                && budget.LookedUpAt(book.Id) == null)
            .MaxBy(book => book.Id);
    }

    private async Task LookUpAsync(
        IServiceProvider services,
        Indexer indexer,
        Audiobook book,
        CancellationToken cancellationToken)
    {
        var catalogue = services.GetRequiredService<AbookLinkCatalogue>();
        var query = IndexerQuerySanitizer.Sanitize(new AutomaticSearchResultClassifier(logger).BuildSearchQuery(book));
        if (string.IsNullOrWhiteSpace(query))
        {
            return;
        }

        var releases = (await catalogue.FindAsync(indexer, query, cancellationToken))
            .Select(release => (Release: release, Result: ToResult(release, indexer)))
            .Where(found => found.Result != null)
            .ToDictionary(found => found.Result!.Id, found => (found.Release, Result: found.Result!));
        logger.LogInformation("abook.link has {Count} releases for '{Title}'",
            releases.Count, LogRedaction.SanitizeText(book.Title));
        var earlier = await services.GetRequiredService<IDownloadRepository>().GetByAudiobookIdAsync(book.Id, cancellationToken);
        var left = UpgradeCandidatePolicy.ExcludeAlreadyTried(
            await BlockedReleaseFilter.ExcludeAsync(
                services.GetRequiredService<IBlocklistService>(),
                book.Id,
                [.. releases.Values.Select(found => found.Result)],
                logger),
            earlier);
        var scoring = services.GetRequiredService<IAutomaticSearchScoringService>();
        for (var page = 0; page < MostPages && left.Count > 0; page++)
        {
            // The title and author must be right before a page is opened.
            var likeliest = scoring.SelectBest(await scoring.ScoreAsync(book, left, book.QualityProfile!, cancellationToken));
            if (likeliest == null || !releases.TryGetValue(likeliest.SearchResult.Id, out var chosen))
            {
                return;
            }

            left.RemoveAll(result => result.Id == likeliest.SearchResult.Id);
            var detailed = ToResult(await catalogue.AddDetailsAsync(indexer, chosen.Release, cancellationToken), indexer)
                ?? chosen.Result;
            var assessment = await scoring.ScoreAsync(book, [detailed], book.QualityProfile!, cancellationToken);
            if (scoring.SelectBest(assessment) is not { } best)
            {
                continue;
            }

            if (await scoring.IsCurrentAsync(assessment, book.Id, cancellationToken))
            {
                await DownloadAsync(services, book, best, cancellationToken);
            }

            return;
        }
    }

    private async Task DownloadAsync(
        IServiceProvider services,
        Audiobook book,
        AutomaticCandidateScore best,
        CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        var client = await new AutomaticSearchDownloadClientSelector(scopes, logger)
            .GetAppropriateDownloadClientAsync(best.SearchResult, isTorrent: false);
        if (string.IsNullOrEmpty(client))
        {
            logger.LogWarning("Books from abook.link need SABnzbd or NZBGet, and neither is set up");
            return;
        }

        best.SearchResult.Score = best.TotalScore;
        await services.GetRequiredService<IDownloadService>().StartDownloadAsync(best.SearchResult, client, book.Id);
        logger.LogInformation("Downloading '{Title}' from abook.link", LogRedaction.SanitizeText(book.Title));
    }

    private static SearchResult? ToResult(AbookLinkRelease release, Indexer indexer) =>
        AbookLinkResultMapper.Map(release, indexer) is { } result ? SearchResultConverters.ToSearchResult(result) : null;
}

internal sealed class AbookLinkLookupService(
    IAbookLinkLookupProcessor processor,
    IWorkerCycleRunner cycleRunner) : BackgroundService
{
    /// <summary>At most 6 books an hour.</summary>
    private static readonly TimeSpan BookInterval = TimeSpan.FromMinutes(10);

    protected override Task ExecuteAsync(CancellationToken stoppingToken) => cycleRunner.RunPeriodicAsync(
        nameof(AbookLinkLookupService),
        initialDelay: TimeSpan.FromMinutes(5),
        intervalProvider: () => BookInterval,
        runCycle: processor.RunCycleAsync,
        cancellationToken: stoppingToken);
}
