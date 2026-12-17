namespace Listenarr.Application.Common
{
    /// <summary>
    /// The place a release comes from cannot deliver it now. The download client was never asked, so nothing is
    /// wrong with that.
    /// </summary>
    public class DownloadSourceException : DownloadClientSubmissionException
    {
        public DownloadSourceException(string message) : base(message)
        {
        }

        public DownloadSourceException(string message, Exception innerException) : base(message, innerException)
        {
        }
    }
}
