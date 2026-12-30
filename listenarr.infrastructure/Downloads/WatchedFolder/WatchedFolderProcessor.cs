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
    internal const string Source = "Watched folder";

    /// <summary>How long nothing in a folder may change before it counts as finished.</summary>
    internal static readonly TimeSpan Settled = TimeSpan.FromMinutes(4);

    /// <summary>How long a folder that fits no book is left alone, in case the book is added later.</summary>
    internal static readonly TimeSpan TryAgain = FolderWatch.TryAgain;

    private readonly FolderWatch _watch = new(clock, logger);

    public WatchedFolderReport Report => _watch.Report;

    public async Task RunCycleAsync(CancellationToken cancellationToken)
    {
        using var scope = scopes.CreateScope();
        var services = scope.ServiceProvider;
        var settings = await services.GetRequiredService<IUpgradeSettingsStore>().GetAsync(cancellationToken);
        if (settings.WatchedFolder.Length == 0)
        {
            _watch.Stop();
            return;
        }

        WatchedFolderMatcher? matcher = null;
        await _watch.RunAsync(
            services,
            new FolderWatchOptions(settings.WatchedFolder, Source, settings.DeleteImportedFromWatchedFolder, Settled),
            async (folder, token) =>
            {
                matcher ??= await LoadMatcherAsync(services, token);
                var fits = await matcher.FindAsync(folder, token);
                return fits.Count switch
                {
                    0 => new FolderOutcome("Does not match a monitored book that is missing, so it was left alone."),
                    1 => await _watch.SendAsync(services, folder, fits[0], Source, token),
                    _ => new FolderOutcome($"Fits {fits.Count} missing books, so it was left alone. Import it by hand.")
                };
            },
            cancellationToken);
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
}
