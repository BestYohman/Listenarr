namespace Listenarr.Application.Common
{
    /// <summary>
    /// The source a release comes from cannot deliver it, while the source and the download client both work.
    /// Asking again will not help, so the release is left out of later searches for the book.
    /// </summary>
    public sealed class ReleaseUnavailableException(string message) : DownloadClientSubmissionException(message);
}
