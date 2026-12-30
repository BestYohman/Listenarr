/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program. If not, see <https://www.gnu.org/licenses/>.
 */

using System.Collections.Concurrent;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Downloads.WatchedFolder;

/// <summary>
/// Takes in whatever books are put into the automatic import folder: finds each one at Audible, adds it to the library
/// when it is new, and hands its files to the normal import, which names and places them.
/// </summary>
public sealed class AutoImportProcessor(
    IServiceScopeFactory scopes,
    TimeProvider clock,
    ILogger<AutoImportProcessor> logger) : IAutoImportProcessor
{
    internal const string Source = "Automatic import";

    /// <summary>How long nothing about a book may change before it counts as complete.</summary>
    internal static readonly TimeSpan Settled = TimeSpan.FromMinutes(2);

    private sealed record Choice(string Asin, string Region);

    private readonly FolderWatch _watch = new(clock, logger);
    private readonly ConcurrentDictionary<string, Choice> _choices = new(StringComparer.Ordinal);

    public WatchedFolderReport Report => _watch.Report;

    public bool Choose(string chooseId, string asin, string region)
    {
        if (!Report.Items.Any(item => item.ChooseId == chooseId))
        {
            return false;
        }

        _choices[chooseId] = new Choice(asin.Trim().ToUpperInvariant(), region);
        _watch.AskAgain(chooseId);
        return true;
    }

    public async Task RunCycleAsync(CancellationToken cancellationToken)
    {
        using var scope = scopes.CreateScope();
        var services = scope.ServiceProvider;
        var settings = await services.GetRequiredService<IUpgradeSettingsStore>().GetAsync(cancellationToken);
        if (settings.AutoImportFolder.Length == 0)
        {
            _watch.Stop();
            _choices.Clear();
            return;
        }

        Library? library = null;
        await _watch.RunAsync(
            services,
            new FolderWatchOptions(
                settings.AutoImportFolder, Source, settings.DeleteImportedFromAutoImportFolder, Settled, LooseFiles: true),
            async (folder, token) =>
            {
                if (IsBeingWritten(folder))
                {
                    return new FolderOutcome("Waiting until another program has finished with these files.", TryAgainSoon: true);
                }

                library ??= await Library.LoadAsync(services, token);
                return await ImportAsync(services, settings, library, folder, token);
            },
            cancellationToken);
    }

    private async Task<FolderOutcome> ImportAsync(
        IServiceProvider services,
        UpgradeSettings settings,
        Library library,
        WatchedBookFolder folder,
        CancellationToken cancellationToken)
    {
        var metadata = services.GetRequiredService<IMetadataService>();
        var app = await services.GetRequiredService<IConfigurationService>().GetApplicationSettingsAsync();
        var region = string.IsNullOrWhiteSpace(app?.DefaultSearchRegion) ? "us" : app.DefaultSearchRegion;
        var language = app?.DefaultSearchLanguage is { Length: > 0 } wanted
            && !wanted.Equals("all", StringComparison.OrdinalIgnoreCase) ? wanted : null;
        var finder = new AutoImportFinder(
            services.GetRequiredService<AudibleService>(),
            services.GetRequiredService<IAudiobookMetadataService>(),
            services.GetRequiredService<IAutomaticSearchScoringService>(),
            metadata,
            region,
            language);

        if (_choices.TryRemove(FolderWatch.IdOf(folder.Path), out var choice))
        {
            return await finder.RecordAsync(choice.Asin, choice.Region) is { } chosen
                ? await AddAndSendAsync(services, settings, library, folder, chosen, cancellationToken)
                : new FolderOutcome("Audible has no details for the book you chose. Choose another one.", CanChoose: true);
        }

        var (tags, length) = await ReadAudioAsync(metadata, folder, cancellationToken);
        var guess = AutoImportFinder.Guesses(folder, tags).FirstOrDefault();

        // A book in the library already, such as one still missing, needs no look at Audible.
        var known = await new WatchedFolderMatcher(
            services.GetRequiredService<IAutomaticSearchScoringService>(), metadata, library.Books)
            .FindAsync(folder, cancellationToken);
        if (known.Count > 0)
        {
            var missing = known.Where(book => !library.HasFiles(book)).ToList();
            return missing.Count switch
            {
                0 => new FolderOutcome($"You already have {known[0].Title}, so it was left alone."),
                1 when AutoImportFinder.HasLengthOf(length, missing[0].Runtime) =>
                    await _watch.SendAsync(services, folder, missing[0], Source, cancellationToken),
                1 => new FolderOutcome(
                    $"Looks like {missing[0].Title}, but its length is very different from these files. Some may be missing. Choose the book if it is right.",
                    CanChoose: true,
                    Guess: guess),
                _ => new FolderOutcome("Fits more than one book in your library. Choose the right one.", CanChoose: true, Guess: guess)
            };
        }

        // Without its length, a file on its own could be one chapter of a book.
        if (length == null && File.Exists(folder.Path))
        {
            return new FolderOutcome(
                "Listenarr could not read how long this file is, so it may be only part of a book. Choose the book.",
                CanChoose: true,
                Guess: guess);
        }

        var found = await finder.FindAsync(folder, tags, length, cancellationToken);
        return found.Record is { } record
            ? await AddAndSendAsync(services, settings, library, folder, record, cancellationToken)
            : new FolderOutcome(found.Problem!, CanChoose: true, Guess: guess);
    }

    private async Task<FolderOutcome> AddAndSendAsync(
        IServiceProvider services,
        UpgradeSettings settings,
        Library library,
        WatchedBookFolder folder,
        AudibleBookMetadata record,
        CancellationToken cancellationToken)
    {
        var added = await services.GetRequiredService<ILibraryAddService>().AddToLibraryAsync(
            new LibraryAddOperationRequest
            {
                Metadata = record,
                // Its files are here, so there is nothing to look for.
                Monitored = false,
                DestinationRoot = settings.AutoImportLibrary.Length > 0 ? settings.AutoImportLibrary : null,
                HistorySource = "AutoImport",
                HistoryMessage = $"Audiobook '{record.Title}' added from the automatic import folder"
            },
            cancellationToken);
        if (added.Audiobook is not { } book)
        {
            return new FolderOutcome(
                $"{record.Title} could not be added. {added.ValidationMessage ?? added.Message}",
                CanChoose: true);
        }

        if (added.AlreadyExists && library.HasFiles(book))
        {
            return new FolderOutcome($"You already have {book.Title}, so it was left alone.");
        }

        if (added.Added)
        {
            library.Books.Add(book);
        }

        return await _watch.SendAsync(services, folder, book, Source, cancellationToken);
    }

    /// <summary>The first file's tags, and how long all files together are. Null when a file does not say.</summary>
    private static async Task<(AudioMetadata? Tags, TimeSpan? Length)> ReadAudioAsync(
        IMetadataService metadata,
        WatchedBookFolder folder,
        CancellationToken cancellationToken)
    {
        AudioMetadata? tags = null;
        TimeSpan? length = TimeSpan.Zero;
        foreach (var file in folder.AudioFiles)
        {
            cancellationToken.ThrowIfCancellationRequested();
            var read = await metadata.ExtractFileMetadataAsync(file);
            tags ??= read;
            length = read?.Duration > TimeSpan.Zero ? length + read.Duration : null;
        }

        return (tags, length);
    }

    /// <summary>A large file being copied here has its full size from the start, so ask whether it is still open.</summary>
    private static bool IsBeingWritten(WatchedBookFolder folder) => folder.AudioFiles.Any(file =>
    {
        try
        {
            using var opened = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.Read);
            return false;
        }
        catch (IOException)
        {
            return true;
        }
    });

    /// <summary>The books there are, and which of them have files.</summary>
    private sealed record Library(List<Audiobook> Books, IReadOnlyDictionary<int, int> FileCounts)
    {
        public bool HasFiles(Audiobook book) => FileCounts.TryGetValue(book.Id, out var count) && count > 0;

        public static async Task<Library> LoadAsync(IServiceProvider services, CancellationToken cancellationToken) => new(
            await services.GetRequiredService<IAudiobookRepository>().GetAllAsync(),
            await services.GetRequiredService<IAudiobookFileRepository>().GetCountsByAudiobookIdAsync(cancellationToken));
    }
}
