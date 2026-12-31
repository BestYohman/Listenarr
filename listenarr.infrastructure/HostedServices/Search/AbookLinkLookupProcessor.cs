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
    AbookLinkSchedule schedule,
    AbookLinkFirstList first,
    ILogger<AbookLinkLookupProcessor> logger) : IAbookLinkLookupProcessor
{
    // The likeliest release, and one more in case its page shows that it is another edition.
    private const int MostPages = 2;

    private static readonly DownloadStatus[] Unfinished =
    [
        DownloadStatus.Queued, DownloadStatus.Downloading, DownloadStatus.Paused, DownloadStatus.Processing,
        DownloadStatus.Ready, DownloadStatus.Completed, DownloadStatus.ImportPending, DownloadStatus.ImportBlocked
    ];

    private sealed record Turn(Audiobook Book, AbookLinkFirst? First);

    public async Task RunCycleAsync(CancellationToken cancellationToken)
    {
        using var scope = scopes.CreateScope();
        var services = scope.ServiceProvider;
        var indexer = (await services.GetRequiredService<IIndexerRepository>().GetEnabledAsync(true, cancellationToken))
            .FirstOrDefault(indexer => indexer.Implementation == AbookLinkClient.Implementation);
        if (string.IsNullOrWhiteSpace(indexer?.ApiKey))
        {
            schedule.Stop();
            return;
        }

        // Whether or not there is room for a book now, the next chance is at another moment.
        if (!schedule.IsDue()
            || !budget.HasRoomForABook
            || services.GetRequiredService<IUsenetPostFinder>().ReasonToWait != null
            || await NextBookAsync(services, cancellationToken) is not { } turn)
        {
            return;
        }

        var errand = services.GetRequiredService<AbookLinkErrand>();
        errand.IsAutomatic = true;
        errand.NzbKingFirst = turn.First != null;
        await FetchAsync(services, indexer, turn, cancellationToken);
    }

    private async Task FetchAsync(
        IServiceProvider services,
        Indexer indexer,
        Turn turn,
        CancellationToken cancellationToken)
    {
        var (book, chosen) = turn;
        var title = LogRedaction.SanitizeText(book.Title);
        budget.MarkLookedUp(book.Id);
        try
        {
            if (chosen != null)
            {
                await UnblockAsync(services, chosen);
            }

            schedule.Report(title, await LookUpAsync(services, indexer, book, cancellationToken));
            Finish(chosen);
        }
        catch (ReleaseUnavailableException exception)
        {
            logger.LogInformation("'{Title}' could not be had from abook.link: {Reason}", title, exception.Message);
            schedule.Report(title, exception.Message);
            Finish(chosen);
        }
        catch (Exception exception) when (
            exception is AbookLinkException or DownloadClientSubmissionException or OperationCanceledException)
        {
            // Not the book's fault, so it has its turn again.
            budget.MarkLookedUp(book.Id, lookedUp: false);
            if (chosen != null)
            {
                first.MoveToEnd(chosen);
            }

            if (exception is OperationCanceledException)
            {
                throw;
            }

            logger.LogWarning("Looking up '{Title}' at abook.link was cut short: {Reason}", title, exception.Message);
            schedule.Report(title, $"Later. {exception.Message}");
        }
    }

    private void Finish(AbookLinkFirst? chosen)
    {
        if (chosen != null)
        {
            first.Remove(chosen);
        }
    }

    /// <summary>
    /// A monitored book without files. Those the user wants first come first. Then it is one that the other indexers have
    /// been asked for and that was not looked up in the last 30 days, the one added last before the others.
    /// </summary>
    private async Task<Turn?> NextBookAsync(IServiceProvider services, CancellationToken cancellationToken)
    {
        var counts = await services.GetRequiredService<IAudiobookFileRepository>().GetCountsByAudiobookIdAsync(cancellationToken);
        var busy = (await services.GetRequiredService<IDownloadRepository>().GetActiveAudiobookIdsAsync(Unfinished)).ToHashSet();
        var missing = (await services.GetRequiredService<IAudiobookRepository>()
                .GetMonitoredAudiobooksForSearchAsync(DateTime.MaxValue, cancellationToken))
            .Where(book => book.QualityProfile != null && counts.GetValueOrDefault(book.Id) == 0)
            .ToDictionary(book => book.Id);
        foreach (var chosen in first.Items)
        {
            if (!missing.TryGetValue(chosen.AudiobookId, out var wanted))
            {
                // It has files by now, or is not wanted any more.
                first.Remove(chosen);
            }
            else if (!busy.Contains(wanted.Id))
            {
                return new Turn(wanted, chosen);
            }
        }

        return missing.Values
            .Where(book => book.LastSearchTime != null && !busy.Contains(book.Id) && budget.LookedUpAt(book.Id) == null)
            .MaxBy(book => book.Id) is { } next
                ? new Turn(next, First: null)
                : null;
    }

    private static async Task UnblockAsync(IServiceProvider services, AbookLinkFirst chosen)
    {
        var blocklist = services.GetRequiredService<IBlocklistService>();
        foreach (var blocked in (await blocklist.GetForAudiobookAsync(chosen.AudiobookId))
            .Where(blocked => blocked.Title == chosen.Title))
        {
            await blocklist.DeleteAsync(blocked.Id);
        }
    }

    /// <returns>What came of it, for the user.</returns>
    private async Task<string> LookUpAsync(
        IServiceProvider services,
        Indexer indexer,
        Audiobook book,
        CancellationToken cancellationToken)
    {
        var catalogue = services.GetRequiredService<AbookLinkCatalogue>();
        var query = IndexerQuerySanitizer.Sanitize(new AutomaticSearchResultClassifier(logger).BuildSearchQuery(book));
        if (string.IsNullOrWhiteSpace(query))
        {
            return "The book has no title to search for.";
        }

        var releases = (await catalogue.FindAsync(indexer, query, cancellationToken))
            .Select(release => (Release: release, Result: ToResult(release, indexer)))
            .Where(found => found.Result != null)
            .ToDictionary(found => found.Result!.Id, found => (found.Release, Result: found.Result!));
        logger.LogInformation("abook.link has {Count} releases for '{Title}'",
            releases.Count, LogRedaction.SanitizeText(book.Title));
        var earlier = await services.GetRequiredService<IDownloadRepository>().GetByAudiobookIdAsync(book.Id, cancellationToken);
        // By title: the usual comparison needs the size, which is not known before the page is opened.
        var blocked = (await services.GetRequiredService<IBlocklistService>().GetForAudiobookAsync(book.Id))
            .Select(release => release.Title)
            .ToHashSet(StringComparer.OrdinalIgnoreCase);
        var left = UpgradeCandidatePolicy.ExcludeAlreadyTried(
            [.. releases.Values.Select(found => found.Result).Where(result => !blocked.Contains(result.Title))],
            earlier);
        var scoring = services.GetRequiredService<IAutomaticSearchScoringService>();
        for (var page = 0; page < MostPages && left.Count > 0; page++)
        {
            // The title and author must be right before a page is opened.
            var likeliest = scoring.SelectBest(await scoring.ScoreAsync(book, left, book.QualityProfile!, cancellationToken));
            if (likeliest == null || !releases.TryGetValue(likeliest.SearchResult.Id, out var chosen))
            {
                break;
            }

            left.RemoveAll(result => result.Id == likeliest.SearchResult.Id);
            var detailed = ToResult(await catalogue.AddDetailsAsync(indexer, chosen.Release, cancellationToken), indexer)
                ?? chosen.Result;
            var assessment = await scoring.ScoreAsync(book, [detailed], book.QualityProfile!, cancellationToken);
            if (scoring.SelectBest(assessment) is not { } best)
            {
                continue;
            }

            return await scoring.IsCurrentAsync(assessment, book.Id, cancellationToken)
                ? await DownloadAsync(services, book, best, cancellationToken)
                : "The book was changed meanwhile.";
        }

        return releases.Count == 0
            ? "Not on abook.link."
            : $"abook.link has {releases.Count} releases, but none that fits this book.";
    }

    private async Task<string> DownloadAsync(
        IServiceProvider services,
        Audiobook book,
        AutomaticCandidateScore best,
        CancellationToken cancellationToken)
    {
        var client = await new AutomaticSearchDownloadClientSelector(scopes, logger)
            .GetAppropriateDownloadClientAsync(best.SearchResult, isTorrent: false);
        if (string.IsNullOrEmpty(client)
            || await services.GetRequiredService<IConfigurationService>().GetDownloadClientConfigurationAsync(client) is not { } settings)
        {
            throw new DownloadSourceException("Books from abook.link need SABnzbd or NZBGet, and neither is set up.");
        }

        // An unlock is used up and thanks someone, so not while the files have nowhere to go.
        if (await services.GetRequiredService<IDownloadClientGateway>().TestConnectionAsync(settings, cancellationToken)
            is (false, var problem))
        {
            throw new DownloadSourceException($"{settings.Name} does not answer: {problem}");
        }

        await services.GetRequiredService<AbookLinkErrand>().PauseAsync(AbookLinkStep.Unlock, cancellationToken);
        best.SearchResult.Score = best.TotalScore;
        var download = await services.GetRequiredService<IDownloadService>()
            .StartDownloadAsync(best.SearchResult, client, book.Id);
        if (string.IsNullOrEmpty(download))
        {
            return "Another copy was already downloading.";
        }

        logger.LogInformation("Downloading '{Title}' from abook.link", LogRedaction.SanitizeText(book.Title));
        return $"Sent to {settings.Name}.";
    }

    private static SearchResult? ToResult(AbookLinkRelease release, Indexer indexer) =>
        AbookLinkResultMapper.Map(release, indexer) is { } result ? SearchResultConverters.ToSearchResult(result) : null;
}

internal sealed class AbookLinkLookupService(
    IAbookLinkLookupProcessor processor,
    IWorkerCycleRunner cycleRunner) : BackgroundService
{
    /// <summary>How often it looks whether it is time for a book.</summary>
    private static readonly TimeSpan Look = TimeSpan.FromMinutes(1);

    protected override Task ExecuteAsync(CancellationToken stoppingToken) => cycleRunner.RunPeriodicAsync(
        nameof(AbookLinkLookupService),
        initialDelay: TimeSpan.FromMinutes(2),
        intervalProvider: () => Look,
        runCycle: processor.RunCycleAsync,
        cancellationToken: stoppingToken);
}
