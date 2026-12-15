
namespace Listenarr.Application.Downloads.Contracts
{
    // FirstImportFileCount: how many audio files this download started importing while the book had
    // none, or 0. A later attempt then adds what is missing instead of being compared with its own
    // half-finished copy. FirstImportSources: those files, so that the ones left over keep their numbers
    // and a copy that came from somewhere else in the meantime is recognised.
    // ApprovedFiles: the signature of the existing files the user agreed to replace, and no others.
    public sealed record DownloadImportOptions(
        bool ForceArchiveExtraction = false,
        Guid? CompatibilityBatchId = null,
        bool ForceCopyAndRetainSource = false,
        DownloadProcessingJob? ProcessingJob = null,
        string? ApprovedFiles = null,
        int FirstImportFileCount = 0,
        IReadOnlyList<ImportSourceFile>? FirstImportSources = null);

    public sealed record ImportSourceFile(string Path, long Length);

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
