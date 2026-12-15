
namespace Listenarr.Application.Downloads.Contracts
{
    /// <param name="ForceArchiveExtraction"></param>

    /// <param name="CompatibilityBatchId"></param>
    /// <param name="ForceCopyAndRetainSource"></param>
    /// <param name="ProcessingJob"></param>
    /// <param name="ReplacementApproved"></param>    /// <param name="FirstImportFileCount">
    /// How many audio files this download started importing while the book had none, or 0. A later
    /// attempt then adds what is missing instead of being compared with its own half-finished copy.
    /// </param>
    public sealed record DownloadImportOptions(
        bool ForceArchiveExtraction = false,
        Guid? CompatibilityBatchId = null,
        bool ForceCopyAndRetainSource = false,
        DownloadProcessingJob? ProcessingJob = null,
        bool ReplacementApproved = false,
        int FirstImportFileCount = 0);

    public sealed record UpgradeFile(string Source, string Destination, FilePublicationSourceProof Proof, AudioMetadata Metadata);

    /// <summary>
    /// Download import responsible for processing a given download importation
    /// </summary>
    public interface IDownloadImportService
    {
        /// <summary>
        /// Import files for a given audiobook
        /// - Handles archives
        /// - Handles quality profiles
        /// - Handles naming patterns
        /// </summary>
        /// <param name="audiobook">Audiobook for which we are importing files</param>
        /// <param name="files">List of files to import as reported by the IDownloadClientGateway</param>
        /// <param name="ct"></param>
        /// <param name="options">Per-download import requirements that supplement global settings.</param>
        /// <returns></returns>
        /// <exception cref="InvalidOperationException">If arguments are not consistent (missing audiobook base path for example)</exception>
        /// <exception cref="IOException">Thrown if we are unable to process one archive</exception>
        Task<List<ImportResult>> ImportDownloadFilesAsync(
            Audiobook audiobook,
            List<string> files,
            CancellationToken ct = default,
            DownloadImportOptions? options = null);
    }
}
