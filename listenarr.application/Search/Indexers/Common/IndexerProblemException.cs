namespace Listenarr.Application.Search.Indexers.Common;

/// <summary>
/// An indexer could not be searched, which is not the same as having nothing. The message is for the user and
/// holds no key or address.
/// </summary>
public sealed class IndexerProblemException : Exception
{
    public IndexerProblemException(string message) : base(message)
    {
    }

    public IndexerProblemException(string message, Exception innerException) : base(message, innerException)
    {
    }

    /// <summary>The indexer asked Listenarr to slow down, and how long it said to wait, when it said.</summary>
    public static IndexerProblemException SlowDown(string message, TimeSpan? retryAfter) =>
        new(message) { AskedToSlowDown = true, RetryAfter = retryAfter };

    public bool AskedToSlowDown { get; private init; }

    public TimeSpan? RetryAfter { get; private init; }
}
