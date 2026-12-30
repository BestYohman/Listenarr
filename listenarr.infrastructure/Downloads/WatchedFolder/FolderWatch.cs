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
using System.Security.Cryptography;
using System.Text;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Downloads.WatchedFolder;

/// <summary>One of the folders that Listenarr imports books from.</summary>
/// <param name="Folder">The folder.</param>
/// <param name="Source">What Listenarr's own records call a book that came from here.</param>
/// <param name="DeleteImported">Whether a book is deleted here once it is in the library.</param>
/// <param name="Settled">How long nothing about a book may change before it counts as complete.</param>
/// <param name="LooseFiles">Whether a file on its own is a book.</param>
internal sealed record FolderWatchOptions(
    string Folder,
    string Source,
    bool DeleteImported,
    TimeSpan Settled,
    bool LooseFiles = false);

/// <summary>What came of one book.</summary>
/// <param name="Message">For the settings page.</param>
/// <param name="Sent">Whether it was handed to the import.</param>
/// <param name="CanChoose">Whether the owner can say which book it is.</param>
/// <param name="Guess">What it seems to be, to search for.</param>
/// <param name="TryAgainSoon">Whether to try at the next check already.</param>
internal sealed record FolderOutcome(
    string Message,
    bool Sent = false,
    bool CanChoose = false,
    WatchedFolderName.Reading? Guess = null,
    bool TryAgainSoon = false);

/// <summary>
/// Goes through a folder again and again: waits until each book there is complete, offers it for import, remembers
/// what came of it, and tidies up behind the finished imports.
/// </summary>
internal sealed class FolderWatch(TimeProvider clock, ILogger logger)
{
    /// <summary>How long a book that could not be imported is left alone before it is tried again.</summary>
    internal static readonly TimeSpan TryAgain = TimeSpan.FromMinutes(30);

    private const int MostSentShown = 10;

    private sealed record Seen(string Signature, DateTimeOffset Since, DateTimeOffset? TriedAt = null, FolderOutcome? Outcome = null);

    private readonly Dictionary<string, Seen> _seen = new(StringComparer.Ordinal);
    private readonly ConcurrentDictionary<string, bool> _askedAgain = new(StringComparer.Ordinal);
    private readonly List<WatchedFolderItem> _sent = [];
    private volatile WatchedFolderReport _report = WatchedFolderReport.Empty;

    public WatchedFolderReport Report => _report;

    /// <summary>A short name for a book's path, so that the settings page can refer to it.</summary>
    public static string IdOf(string path) => Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(path)))[..16];

    /// <summary>Tries a book again at the next check, without waiting.</summary>
    public void AskAgain(string id) => _askedAgain[id] = true;

    public void Stop()
    {
        _seen.Clear();
        _sent.Clear();
        _askedAgain.Clear();
        _report = WatchedFolderReport.Empty;
    }

    public async Task RunAsync(
        IServiceProvider services,
        FolderWatchOptions options,
        Func<WatchedBookFolder, CancellationToken, Task<FolderOutcome>> import,
        CancellationToken cancellationToken)
    {
        var now = clock.GetUtcNow();
        var imported = await new WatchedFolderCleanup(services, options, logger).RunAsync(cancellationToken);
        foreach (var done in imported)
        {
            _sent.RemoveAll(item => item.Name == done.Item.Name);
        }

        foreach (var done in imported.Where(done => done.Deleted))
        {
            AddSent(done.Item);
        }

        IReadOnlyList<WatchedBookFolder> folders;
        try
        {
            folders = WatchedBookFolder.Find(options.Folder, options.LooseFiles);
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            logger.LogWarning("{Source}: the folder could not be read: {Problem}", options.Source, exception.Message);
            _report = new WatchedFolderReport(now, "Listenarr could not open the folder. It will try again.", [.. _sent]);
            return;
        }

        foreach (var gone in _seen.Keys.Except(folders.Select(folder => folder.Path)).ToList())
        {
            _seen.Remove(gone);
        }

        var items = new List<WatchedFolderItem>();
        for (var index = 0; index < folders.Count; index++)
        {
            cancellationToken.ThrowIfCancellationRequested();
            var folder = folders[index];
            if (imported.FirstOrDefault(done => done.Path == folder.Path && !done.Deleted) is { } kept)
            {
                items.Add(kept.Item);
                continue;
            }

            if (!_seen.TryGetValue(folder.Path, out var seen) || seen.Signature != folder.Signature)
            {
                seen = _seen[folder.Path] = new Seen(folder.Signature, now);
            }

            if (now - seen.Since < options.Settled)
            {
                items.Add(new WatchedFolderItem(folder.Names[0], "Waiting until all of it has arrived."));
                continue;
            }

            if (seen.TriedAt is { } tried && now - tried < TryAgain && !_askedAgain.ContainsKey(IdOf(folder.Path)))
            {
                items.Add(ItemOf(folder, seen.Outcome!));
                continue;
            }

            // A round over many books takes a while, so show how far it is.
            _report = new WatchedFolderReport(now, null, Shown([
                .. items,
                .. folders.Skip(index).Select(next => new WatchedFolderItem(next.Names[0], "Waiting for its turn."))]));
            _askedAgain.TryRemove(IdOf(folder.Path), out _);
            var outcome = await TryAsync(options, folder, import, cancellationToken);

            // Once sent, Activity decides. Only a change to the files brings it back here.
            _seen[folder.Path] = seen with
            {
                TriedAt = outcome.Sent ? DateTimeOffset.MaxValue : outcome.TryAgainSoon ? null : now,
                Outcome = outcome
            };
            if (outcome.Sent)
            {
                AddSent(ItemOf(folder, outcome));
            }
            else
            {
                items.Add(ItemOf(folder, outcome));
            }
        }

        _report = new WatchedFolderReport(now, null, Shown(items));
    }

    private async Task<FolderOutcome> TryAsync(
        FolderWatchOptions options,
        WatchedBookFolder folder,
        Func<WatchedBookFolder, CancellationToken, Task<FolderOutcome>> import,
        CancellationToken cancellationToken)
    {
        try
        {
            return await import(folder, cancellationToken);
        }
        catch (Exception exception) when (!cancellationToken.IsCancellationRequested
            && exception is not (OutOfMemoryException or StackOverflowException))
        {
            // One book must not keep the ones after it from being looked at.
            logger.LogWarning(exception, "{Source}: '{Name}' could not be imported", options.Source, folder.Names[0]);
            return new FolderOutcome("Something went wrong with this one. Listenarr will try again in 30 minutes.");
        }
    }

    /// <summary>Hands a book's files to the normal import, with all its checks.</summary>
    public async Task<FolderOutcome> SendAsync(
        IServiceProvider services,
        WatchedBookFolder folder,
        Audiobook book,
        string source,
        CancellationToken cancellationToken)
    {
        var downloads = services.GetRequiredService<IDownloadRepository>();
        var earlier = await downloads.GetByAudiobookIdAsync(book.Id, cancellationToken);
        if (earlier.Any(download => Unfinished.Contains(download.Status)
            || download.Status != DownloadStatus.Moved
                && string.Equals(download.DownloadPath, folder.Path, StringComparison.OrdinalIgnoreCase)))
        {
            return new FolderOutcome($"{book.Title} already has a download in Activity, so it was left alone for now.");
        }

        var now = clock.GetUtcNow().UtcDateTime;
        var download = new Download
        {
            AudiobookId = book.Id,
            Title = folder.Names[0],
            Status = DownloadStatus.Completed,
            Progress = 100,
            TotalSize = folder.Size,
            DownloadedSize = folder.Size,
            DownloadPath = folder.Path,
            StartedAt = now,
            CompletedAt = now,
            // Files that are on disk already take the same way in as those Listenarr fetches itself.
            DownloadClientId = DirectDownloadMetadataKeys.ClientId,
            Metadata = new Dictionary<string, object>
            {
                ["Source"] = source,
                [DirectDownloadMetadataKeys.DownloadType] = DirectDownloadMetadataKeys.ClientId
            }
        };
        await downloads.AddAsync(download);
        await services.GetRequiredService<IDownloadProcessingJobService>().EnqueueAsync(download);
        logger.LogInformation("{Source}: importing '{Name}' as '{Title}'", source, folder.Names[0], book.Title);
        return new FolderOutcome($"Sent for import as {book.Title}.", Sent: true);
    }

    // The book already has a download that is not finished with, and may only have one at a time.
    private static readonly DownloadStatus[] Unfinished =
    [
        DownloadStatus.Queued, DownloadStatus.Downloading, DownloadStatus.Paused, DownloadStatus.Processing,
        DownloadStatus.Ready, DownloadStatus.Completed, DownloadStatus.ImportPending, DownloadStatus.ImportBlocked
    ];

    private static WatchedFolderItem ItemOf(WatchedBookFolder folder, FolderOutcome outcome) => new(
        folder.Names[0],
        outcome.Message,
        outcome.CanChoose ? IdOf(folder.Path) : null,
        outcome.Guess?.Title,
        outcome.Guess?.Author);

    private List<WatchedFolderItem> Shown(IEnumerable<WatchedFolderItem> items) =>
        [.. items.Where(item => !_sent.Contains(item)), .. _sent];

    private void AddSent(WatchedFolderItem item)
    {
        _sent.Insert(0, item);
        if (_sent.Count > MostSentShown)
        {
            _sent.RemoveAt(MostSentShown);
        }
    }
}
