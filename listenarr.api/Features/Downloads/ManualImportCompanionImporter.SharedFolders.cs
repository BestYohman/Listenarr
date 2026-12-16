using Listenarr.Domain.Common;

namespace Listenarr.Api.Features.Downloads;

public sealed partial class ManualImportCompanionImporter
{
    /// <summary>
    /// The files in a source folder that go along with the selected book. A folder that also holds
    /// something that may be another book gives up only the files named after the selected ones.
    /// </summary>
    private async Task<IReadOnlyList<string>> ListCompanionsAsync(
        string directory,
        string? title,
        IReadOnlySet<string> selectedSourceFiles,
        IReadOnlyDictionary<string, int> trackedFiles,
        IReadOnlyCollection<FileUtils.AudioMatchProfile> selectedAudioProfiles,
        FileSystemPathSemantics semantics,
        IEnumerable<string> importBlacklist)
    {
        if (!_fileSystem.DirectoryExists(directory))
        {
            return [];
        }

        var beside = _fileSystem.EnumerateFiles(directory, "*", SearchOption.TopDirectoryOnly)
            .Select(Path.GetFullPath)
            .Where(file => !selectedSourceFiles.Contains(file))
            .Distinct(semantics.Comparer)
            .ToList();
        var matchingAudio = new HashSet<string>(semantics.Comparer);
        foreach (var audio in beside.Where(file => FileUtils.IsAudioFile(file) && !trackedFiles.ContainsKey(file)))
        {
            var profile = await BuildAudioMatchProfileAsync(audio);
            if (profile != null && FileUtils.IsPartOfSameBook(profile, selectedAudioProfiles))
            {
                matchingAudio.Add(audio);
            }
        }

        var companions = beside.Where(file => !FileUtils.IsBlacklistedFile(file, importBlacklist)).ToList();
        if (!IsSharedWithOtherBooks(directory, title, selectedSourceFiles, matchingAudio, semantics))
        {
            return companions
                .Where(file => !BookCompanionFiles.StaysBehind(
                    file, directory, title, selectedSourceFiles, semantics.Comparer))
                .ToList();
        }

        _logger.LogInformation(
            "{Directory} may also hold other books, so only files named after the selected ones are imported with them",
            directory);
        return companions
            .Where(file => matchingAudio.Contains(file)
                || BookCompanionFiles.IsNamedAfterBook(file, selectedSourceFiles, semantics.Comparer))
            .ToList();
    }

    private async Task<IReadOnlyDictionary<string, int>> LoadTrackedFilesAsync(
        FileSystemPathSemantics semantics,
        CancellationToken cancellationToken) =>
        _audiobookRepository == null || _audiobookFileRepository == null
            ? new Dictionary<string, int>()
            : await TrackedFileOwners.LoadAsync(
                semantics, _audiobookRepository, _audiobookFileRepository, cancellationToken);

    private bool IsSharedWithOtherBooks(
        string directory,
        string? title,
        IReadOnlySet<string> selectedSourceFiles,
        IReadOnlySet<string> matchingAudio,
        FileSystemPathSemantics semantics)
    {
        try
        {
            return BookCompanionFiles.FolderHoldsOtherBooks(
                directory,
                title,
                _fileSystem.EnumerateFiles(directory, "*", SearchOption.AllDirectories)
                    .Select(Path.GetFullPath)
                    .Where(file => !selectedSourceFiles.Contains(file) && !matchingAudio.Contains(file)),
                selectedSourceFiles,
                semantics.Comparer);
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            // What cannot be listed cannot be shown to belong to this book.
            _logger.LogWarning(exception, "Could not list every file below {Directory}", directory);
            return true;
        }
    }
}
