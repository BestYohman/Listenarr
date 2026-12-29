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

using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Downloads.WatchedFolder;

/// <summary>
/// Looks in the watched folder for books that were downloaded by hand. One that fits exactly one missing book is
/// handed to the normal import, with all its checks. Everything else is left where it is.
/// </summary>
public sealed class WatchedFolderProcessor(
    IServiceScopeFactory scopes,
    TimeProvider clock,
    ILogger<WatchedFolderProcessor> logger) : IWatchedFolderProcessor
{
    /// <summary>How long nothing in a folder may change before it counts as finished.</summary>
    internal static readonly TimeSpan Settled = TimeSpan.FromMinutes(4);

    /// <summary>How long a folder that fits no book is left alone, in case the book is added later.</summary>
    internal static readonly TimeSpan TryAgain = TimeSpan.FromMinutes(30);

    private const int MostSentShown = 10;

    // The book already has a download that is not finished with, and may only have one at a time.
    private static readonly DownloadStatus[] Unfinished =
    [
        DownloadStatus.Queued, DownloadStatus.Downloading, DownloadStatus.Paused, DownloadStatus.Processing,
        DownloadStatus.Ready, DownloadStatus.Completed, DownloadStatus.ImportPending, DownloadStatus.ImportBlocked
    ];

    private sealed record Seen(string Signature, DateTimeOffset Since, DateTimeOffset? TriedAt = null, string? Message = null);

    private readonly Dictionary<string, Seen> _seen = new(StringComparer.Ordinal);
    private readonly List<WatchedFolderItem> _sent = [];
    private volatile WatchedFolderReport _report = WatchedFolderReport.Empty;

    public WatchedFolderReport Report => _report;

    public async Task RunCycleAsync(CancellationToken cancellationToken)
    {
        using var scope = scopes.CreateScope();
        var settings = await scope.ServiceProvider.GetRequiredService<IUpgradeSettingsStore>().GetAsync(cancellationToken);
        if (settings.WatchedFolder.Length == 0)
        {
            _seen.Clear();
            _sent.Clear();
            _report = WatchedFolderReport.Empty;
            return;
        }

        var now = clock.GetUtcNow();
        IReadOnlyList<WatchedBookFolder> folders;
        var imported = await new WatchedFolderCleanup(scope.ServiceProvider, settings, logger).RunAsync(cancellationToken);
        foreach (var done in imported)
        {
            _sent.RemoveAll(item => item.Name == done.Item.Name);
        }

        foreach (var done in imported.Where(done => done.Deleted))
        {
            AddSent(done.Item);
        }

        try
        {
            folders = WatchedBookFolder.Find(settings.WatchedFolder);
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            logger.LogWarning("The watched folder could not be read: {Problem}", exception.Message);
            _report = new WatchedFolderReport(now, "Listenarr could not open the watched folder. It will try again.", [.. _sent]);
            return;
        }

        foreach (var gone in _seen.Keys.Except(folders.Select(folder => folder.Path)).ToList())
        {
            _seen.Remove(gone);
        }

        var items = new List<WatchedFolderItem>();
        WatchedFolderMatcher? matcher = null;
        foreach (var folder in folders)
        {
            cancellationToken.ThrowIfCancellationRequested();
            if (imported.FirstOrDefault(done => done.Path == folder.Path && !done.Deleted) is { } kept)
            {
                items.Add(kept.Item);
                continue;
            }

            if (!_seen.TryGetValue(folder.Path, out var seen) || seen.Signature != folder.Signature)
            {
                seen = _seen[folder.Path] = new Seen(folder.Signature, now);
            }

            if (now - seen.Since < Settled)
            {
                items.Add(new WatchedFolderItem(folder.Names[0], "Waiting until the download has finished."));
                continue;
            }

            if (seen.TriedAt is { } tried && now - tried < TryAgain)
            {
                items.Add(new WatchedFolderItem(folder.Names[0], seen.Message!));
                continue;
            }

            matcher ??= await LoadMatcherAsync(scope.ServiceProvider, cancellationToken);
            var (message, sent) = await TryImportAsync(scope.ServiceProvider, matcher, folder, now, cancellationToken);

            // Once sent, Activity decides. Only a change to the files brings it back here.
            _seen[folder.Path] = seen with { TriedAt = sent ? DateTimeOffset.MaxValue : now, Message = message };
            if (sent)
            {
                AddSent(new WatchedFolderItem(folder.Names[0], message));
            }
            else
            {
                items.Add(new WatchedFolderItem(folder.Names[0], message));
            }
        }

        _report = new WatchedFolderReport(now, null, [.. items.Where(item => !_sent.Contains(item)), .. _sent]);
    }

    private void AddSent(WatchedFolderItem item)
    {
        _sent.Insert(0, item);
        if (_sent.Count > MostSentShown)
        {
            _sent.RemoveAt(MostSentShown);
        }
    }

    private static async Task<WatchedFolderMatcher> LoadMatcherAsync(IServiceProvider services, CancellationToken cancellationToken)
    {
        // A book that has files is never replaced from here.
        var counts = await services.GetRequiredService<IAudiobookFileRepository>().GetCountsByAudiobookIdAsync(cancellationToken);
        var monitored = await services.GetRequiredService<IAudiobookRepository>()
            .GetMonitoredAudiobooksForSearchAsync(DateTime.MaxValue, cancellationToken);
        return new WatchedFolderMatcher(
            services.GetRequiredService<IAutomaticSearchScoringService>(),
            services.GetRequiredService<IMetadataService>(),
            [.. monitored.Where(book => counts.GetValueOrDefault(book.Id) == 0)]);
    }

    private async Task<(string Message, bool Sent)> TryImportAsync(
        IServiceProvider services,
        WatchedFolderMatcher matcher,
        WatchedBookFolder folder,
        DateTimeOffset now,
        CancellationToken cancellationToken)
    {
        var fits = await matcher.FindAsync(folder, cancellationToken);
        if (fits.Count == 0)
        {
            return ("Does not match a monitored book that is missing, so it was left alone.", false);
        }

        if (fits.Count > 1)
        {
            return ($"Fits {fits.Count} missing books, so it was left alone. Import it by hand.", false);
        }

        var book = fits[0];
        var downloads = services.GetRequiredService<IDownloadRepository>();
        var earlier = await downloads.GetByAudiobookIdAsync(book.Id, cancellationToken);
        if (earlier.Any(download => Unfinished.Contains(download.Status)
            || download.Status != DownloadStatus.Moved
                && string.Equals(download.DownloadPath, folder.Path, StringComparison.OrdinalIgnoreCase)))
        {
            return ($"{book.Title} already has a download in Activity, so it was left alone for now.", false);
        }

        var download = new Download
        {
            AudiobookId = book.Id,
            Title = folder.Names[0],
            Status = DownloadStatus.Completed,
            Progress = 100,
            TotalSize = folder.Size,
            DownloadedSize = folder.Size,
            DownloadPath = folder.Path,
            StartedAt = now.UtcDateTime,
            CompletedAt = now.UtcDateTime,
            // Files that are on disk already take the same way in as those Listenarr fetches itself.
            DownloadClientId = DirectDownloadMetadataKeys.ClientId,
            Metadata = new Dictionary<string, object>
            {
                ["Source"] = WatchedFolderCleanup.Source,
                [DirectDownloadMetadataKeys.DownloadType] = DirectDownloadMetadataKeys.ClientId
            }
        };
        await downloads.AddAsync(download);
        await services.GetRequiredService<IDownloadProcessingJobService>().EnqueueAsync(download);
        logger.LogInformation("Importing '{Name}' from the watched folder as '{Title}'", folder.Names[0], book.Title);
        return ($"Sent for import as {book.Title}.", true);
    }
}
