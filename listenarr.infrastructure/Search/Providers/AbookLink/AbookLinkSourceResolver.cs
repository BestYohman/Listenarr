using System.Text;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>
/// Gets the download of a chosen abook.link release: unlocks it, looks its search string up on the public
/// Usenet search sites, and puts the password into the NZB, where SABnzbd and NZBGet both look for it.
/// </summary>
public sealed class AbookLinkSourceResolver(
    AbookLinkClient client,
    AbookLinkPause pause,
    IUsenetPostFinder finder,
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
            throw new DownloadClientSubmissionException("This release no longer belongs to an abook.link indexer.");
        }

        if (pause.Reason is { } reason)
        {
            // An unlock is used up and thanks someone, so not for a book that cannot be downloaded now.
            throw new DownloadClientSubmissionException(reason);
        }

        var unlocked = await UnlockAsync(indexer, id, cancellationToken);
        var nzb = await FindFilesAsync(unlocked.SearchString!.Trim(), candidate.Size, cancellationToken)
            ?? throw new ReleaseUnavailableException(
                "The files of this release were not found on NZBIndex or Binsearch, or are no longer complete. "
                + "Listenarr leaves it out of later searches for this book.");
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

    private async Task<NzbDocument?> FindFilesAsync(string searchString, long size, CancellationToken cancellationToken)
    {
        try
        {
            return await finder.FindAsync(searchString, size, cancellationToken);
        }
        catch (DownloadClientSubmissionException)
        {
            pause.FilesCannotBeFound();
            throw;
        }
    }

    private async Task<AbookLinkUnlock> UnlockAsync(Indexer indexer, long id, CancellationToken cancellationToken)
    {
        try
        {
            var unlocked = await client.UnlockAsync(indexer.ApiKey, id, cancellationToken);
            return string.IsNullOrWhiteSpace(unlocked.SearchString)
                ? throw new ReleaseUnavailableException("abook.link gives no search string for this release.")
                : unlocked;
        }
        catch (AbookLinkException exception)
        {
            if (exception.Problem == AbookLinkProblem.UnlockLimit)
            {
                pause.UnlockLimitReached(exception.RetryAfter, exception.Message);
            }

            throw exception.Problem == AbookLinkProblem.ReleaseGone
                ? new ReleaseUnavailableException(exception.Message)
                : new DownloadClientSubmissionException(exception.Message, exception);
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
