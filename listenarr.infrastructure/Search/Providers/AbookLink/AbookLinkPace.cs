namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

public enum AbookLinkStep { SearchAgain, OpenPage, Unlock, LookForFiles, DownloadFiles }

/// <summary>
/// Leaves time between the steps for one book, of a different length each time, so that the sites are never asked several
/// things at once. Listenarr still gives its own name with every request.
/// </summary>
public sealed class AbookLinkPace(Func<TimeSpan, CancellationToken, Task> wait)
{
    /// <param name="step">What comes after the pause.</param>
    /// <param name="isAutomatic">Whether nobody is waiting for the answer.</param>
    /// <param name="cancellationToken">Ends the pause.</param>
    public Task PauseAsync(AbookLinkStep step, bool isAutomatic, CancellationToken cancellationToken)
    {
        var (shortest, longest) = (step, isAutomatic) switch
        {
            (_, false) => (4, 12),
            (AbookLinkStep.Unlock, _) => (45, 240),
            (AbookLinkStep.DownloadFiles, _) => (30, 150),
            _ => (20, 90)
        };
        return wait(Between(TimeSpan.FromSeconds(shortest), TimeSpan.FromSeconds(longest)), cancellationToken);
    }

    internal static TimeSpan Between(TimeSpan shortest, TimeSpan longest) =>
        shortest + (longest - shortest) * Random.Shared.NextDouble();
}

/// <summary>How the book that is being fetched in this scope is to be treated.</summary>
public sealed class AbookLinkErrand(AbookLinkPace pace)
{
    /// <summary>Listenarr fetches it by itself, so it can take its time.</summary>
    public bool IsAutomatic { get; set; }

    /// <summary>It comes from the user's list of books that the other sites did not have.</summary>
    public bool NzbKingFirst { get; set; }

    public Task PauseAsync(AbookLinkStep step, CancellationToken cancellationToken) =>
        pace.PauseAsync(step, IsAutomatic, cancellationToken);
}
