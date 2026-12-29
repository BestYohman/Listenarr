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

namespace Listenarr.Infrastructure.Downloads.WatchedFolder;

internal sealed class WatchedFolderService(
    IWatchedFolderProcessor processor,
    IWorkerCycleRunner cycleRunner) : BackgroundService
{
    private static readonly TimeSpan CheckInterval = TimeSpan.FromMinutes(2);

    protected override Task ExecuteAsync(CancellationToken stoppingToken) => cycleRunner.RunPeriodicAsync(
        nameof(WatchedFolderService),
        initialDelay: TimeSpan.FromMinutes(1),
        intervalProvider: () => CheckInterval,
        runCycle: processor.RunCycleAsync,
        cancellationToken: stoppingToken);
}
