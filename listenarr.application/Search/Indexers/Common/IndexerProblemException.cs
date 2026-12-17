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
}
