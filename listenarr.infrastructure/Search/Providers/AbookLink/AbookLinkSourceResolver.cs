using System.Text;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>
/// Gets the download of a chosen abook.link release: unlocks it, looks its search string up on the
/// Usenet search sites, and puts the password into the NZB, where SABnzbd and NZBGet both look for it.
/// </summary>
public sealed class AbookLinkSourceResolver(
    AbookLinkClient client,
    AbookLinkBudget budget,
    AbookLinkSwitch power,
    AbookLinkNotFoundList notFound,
    IUsenetPostFinder finder,
    AbookLinkErrand errand,
    IIndexerRepository indexers,
    ILogger<AbookLinkSourceResolver> logger) : IDownloadSourceResolver
{
    public int Priority => 100;

    public bool CanResolve(TrustedDownloadCandidate candidate) =>
        candidate.SourceDescriptor.Protocol == DownloadProtocol.Usenet
        && string.Equals(
            candidate.SourceDescriptor.IndexerImplementation,
            AbookLinkClient.Implementation,
            StringComparison.OrdinalIgnoreCase);

    public async Task<PreparedDownloadSubmission> ResolveAsync(
        TrustedDownloadCandidate candidate,
        string? provisionalDownloadId,
        CancellationToken cancellationToken)
    {
        var page = candidate.SourceDescriptor.Locators
            .FirstOrDefault(locator => locator.Kind == DownloadSourceLocatorKind.NzbUrl)?.Value;
        if (AbookLinkResultMapper.ReadId(page) is not { } id
            || candidate.SourceDescriptor.IndexerId is not { } indexerId
            || await indexers.GetByIdAsync(indexerId, cancellationToken) is not { } indexer)
        {
            throw new DownloadSourceException("This release no longer belongs to an abook.link indexer.");
        }

        if (!indexer.IsEnabled)
        {
            throw new DownloadSourceException("abook.link is turned off in Listenarr.");
        }

        // An unlock is used up and thanks someone, so not for a book that cannot be downloaded now.
        if (finder.ReasonToWait is { } reason)
        {
            throw new DownloadSourceException(reason);
        }

        var unlocked = await UnlockAsync(indexer, id, cancellationToken);
        await errand.PauseAsync(AbookLinkStep.LookForFiles, cancellationToken);
        var nzb = await FindFilesAsync(unlocked, id, candidate, cancellationToken);
        logger.LogInformation("Found the files of abook.link release {Release}", id);
        return new PreparedUsenetSubmission(
            candidate.Title,
            candidate.Artist,
            candidate.Album,
            candidate.Source,
            candidate.Quality,
            candidate.Language,
            candidate.Size,
            page!,
            string.IsNullOrWhiteSpace(unlocked.Password) ? nzb.Content : nzb.WithPassword(unlocked.Password.Trim()),
            ToFileName(candidate.Title));
    }

    private async Task<NzbDocument> FindFilesAsync(
        AbookLinkUnlock unlocked,
        long id,
        TrustedDownloadCandidate candidate,
        CancellationToken cancellationToken)
    {
        var outcome = await finder.FindAsync(unlocked.SearchString!, candidate.Size, cancellationToken);
        if (outcome.Nzb is { } nzb)
        {
            budget.FilesLookedFor(found: true);
            notFound.Remove(id);
            return nzb;
        }

        notFound.Add(new AbookLinkNotFound(
            id,
            candidate.Title,
            DateTimeOffset.UtcNow,
            unlocked.SearchString!,
            outcome.SearchedFor,
            unlocked.Password,
            outcome.Report));
        if (outcome.Unanswered is { } sites)
        {
            var reason = $"The release was unlocked, but {sites} could not be searched for its files. Try again later.";
            await TurnOffIfAsync(budget.FilesCannotBeFound(reason));
            throw new DownloadSourceException(reason);
        }

        await TurnOffIfAsync(budget.FilesLookedFor(found: false));
        throw new ReleaseUnavailableException(
            "The files of this release were not found, or are no longer complete. "
            + $"{outcome.Report} Listenarr leaves it out of later searches for this book.");
    }

    private async Task TurnOffIfAsync(string? reason)
    {
        if (reason != null)
        {
            await power.TurnOffAsync(reason);
        }
    }

    private async Task<AbookLinkUnlock> UnlockAsync(Indexer indexer, long id, CancellationToken cancellationToken)
    {
        // Unlocked before, when its files were not found.
        if (notFound.Items.FirstOrDefault(item => item.Id == id) is { } known)
        {
            return new AbookLinkUnlock(known.SearchString, known.Password);
        }

        if (budget.Reason is { } reason)
        {
            throw new DownloadSourceException(reason);
        }

        try
        {
            var unlocked = await client.UnlockAsync(indexer.ApiKey, id, cancellationToken);
            return string.IsNullOrWhiteSpace(unlocked.SearchString)
                ? throw new ReleaseUnavailableException("abook.link gives no search string for this release.")
                : unlocked;
        }
        catch (AbookLinkException exception)
        {
            if (exception.Problem != AbookLinkProblem.ReleaseGone)
            {
                throw new DownloadSourceException(exception.Message, exception);
            }

            await TurnOffIfAsync(budget.FilesLookedFor(found: false));
            throw new ReleaseUnavailableException(exception.Message);
        }
    }

    private static string ToFileName(string title)
    {
        var name = new StringBuilder(title);
        foreach (var character in Path.GetInvalidFileNameChars().Concat("<>:\"/\\|?*"))
        {
            name.Replace(character, '_');
        }

        return $"{name}.nzb";
    }
}
