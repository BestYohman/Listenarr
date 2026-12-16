using Listenarr.Domain.Common;
using Microsoft.Extensions.DependencyInjection;

namespace Listenarr.Infrastructure.Library.Moving;

internal partial class MoveJobProcessor
{
    /// <summary>
    /// The book's own files must be the ones the job was made for. A cover or other companion that the job
    /// lists only has to be there still and not be listed by another book, and one that came since stays
    /// behind: which of them belong to a book can change while the other books in its folder are moved.
    /// </summary>
    private static async Task<bool> BookFilesMatchAsync(
        IServiceProvider services,
        MoveSourceManifest current,
        MoveJob job,
        string source,
        FileSystemPathSemantics semantics,
        CancellationToken cancellationToken)
    {
        var companions = (current.CompanionPaths ?? []).ToHashSet(semantics.Comparer);
        var bookFiles = current.Entries
            .Where(entry => entry.EntryType == MoveJobEntryType.File && !companions.Contains(entry.RelativePath))
            .ToList();
        var bookPaths = bookFiles.Select(entry => entry.RelativePath).ToHashSet(semantics.Comparer);
        var listed = job.Entries
            .Where(entry => entry.EntryType == MoveJobEntryType.File
                && !MoveManifestIdentity.IsBoundaryAuthorization(entry))
            .ToLookup(entry => bookPaths.Contains(entry.RelativePath));
        if (!MoveManifestIdentity.SourceManifestShapesMatch(bookFiles, listed[true], semantics)
            || listed[false].Any(entry =>
                FileUtils.IsAudioFile(entry.RelativePath)
                || new FileInfo(Path.Join(source, entry.RelativePath)) is var file
                    && (!file.Exists || file.Length != entry.Length)))
        {
            return false;
        }

        // Only a companion that no longer counts as this book's can have become another book's file.
        var doubtful = listed[false].Where(entry => !companions.Contains(entry.RelativePath)).ToList();
        if (doubtful.Count == 0)
        {
            return true;
        }

        var owners = await TrackedFileOwners.LoadAsync(
            semantics,
            services.GetRequiredService<IAudiobookRepository>(),
            services.GetRequiredService<IAudiobookFileRepository>(),
            cancellationToken);
        return !doubtful.Any(entry => owners.ContainsKey(
            FileSystemPathIdentity.Canonicalize(Path.Join(source, entry.RelativePath), semantics.Syntax)));
    }
}
