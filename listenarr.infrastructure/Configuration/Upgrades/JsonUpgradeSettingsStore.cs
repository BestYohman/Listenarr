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

using System.Text.Json;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Configuration.Upgrades
{
    /// <summary>Keeps <see cref="UpgradeSettings"/> in <c>config/upgrades.json</c>.</summary>
    public sealed class JsonUpgradeSettingsStore(
        IApplicationPathService paths,
        IServiceScopeFactory scopeFactory,
        ILogger<JsonUpgradeSettingsStore> logger) : IUpgradeSettingsStore
    {
        private static readonly JsonSerializerOptions JsonOptions = new(JsonSerializerDefaults.Web) { WriteIndented = true };
        private readonly SemaphoreSlim _writes = new(1, 1);

        private string SettingsPath => paths.ResolveFromConfig("upgrades.json");

        public async Task<UpgradeSettings> GetAsync(CancellationToken ct = default)
        {
            var file = SettingsPath;
            if (!File.Exists(file))
            {
                return new UpgradeSettings();
            }

            try
            {
                var settings = JsonSerializer.Deserialize<UpgradeSettings>(await File.ReadAllTextAsync(file, ct), JsonOptions);
                return Clean(settings ?? new UpgradeSettings());
            }
            catch (Exception ex) when (ex is JsonException or IOException or UnauthorizedAccessException)
            {
                // Defaults move and delete nothing, so an unreadable file is safe to ignore.
                logger.LogWarning(ex, "Could not read the upgrade settings; replaced copies stay beside their books");
                return new UpgradeSettings();
            }
        }

        public async Task<IReadOnlyList<string>> ValidateAsync(UpgradeSettings settings, CancellationToken ct = default)
        {
            ArgumentNullException.ThrowIfNull(settings);
            var problems = new List<string>();
            if (settings.RecycleBinCleanupDays is < 0 or > UpgradeSettings.MaxCleanupDays)
            {
                problems.Add($"Days to keep replaced copies must be between 0 and {UpgradeSettings.MaxCleanupDays}.");
            }

            if (settings.MaxActiveDownloads is < 0 or > UpgradeSettings.MaxActiveDownloadsLimit
                || settings.MaxActiveMissingDownloads is < 0 or > UpgradeSettings.MaxActiveDownloadsLimit)
            {
                problems.Add($"Downloads at once must be between 0 and {UpgradeSettings.MaxActiveDownloadsLimit}.");
            }

            if (settings.StalledGiveUpHours is < 0 or > UpgradeSettings.MaxStalledHours
                || settings.StalledPartialGiveUpHours is < 0 or > UpgradeSettings.MaxStalledHours)
            {
                problems.Add($"Hours before giving up on a stalled torrent must be between 0 and {UpgradeSettings.MaxStalledHours}.");
            }

            using var scope = scopeFactory.CreateScope();
            var roots = await scope.ServiceProvider.GetRequiredService<IRootFolderRepository>().GetAllAsync();
            // A folder that is already saved may be on a drive that is unplugged just now. That must not
            // stop anything else from being changed.
            var current = await GetAsync(ct);
            var saved = current.RecycleBinPaths.ToHashSet(StringComparer.OrdinalIgnoreCase);
            foreach (var path in Clean(settings).RecycleBinPaths)
            {
                if (!Path.IsPathFullyQualified(path))
                {
                    problems.Add($"'{path}' is not a full folder path.");
                }
                else if (!saved.Contains(path) && !Directory.Exists(path))
                {
                    problems.Add($"'{path}' does not exist or cannot be reached.");
                }
                else if (roots.Any(root => RecycleBinPaths.Overlap(path, root.Path)))
                {
                    problems.Add($"'{path}' overlaps a library folder. Choose a folder outside your library.");
                }
            }

            var cleaned = Clean(settings);
            foreach (var (path, savedPath) in new[]
            {
                (cleaned.WatchedFolder, current.WatchedFolder),
                (cleaned.AutoImportFolder, current.AutoImportFolder)
            })
            {
                if (path.Length > 0 && !string.Equals(path, savedPath, StringComparison.OrdinalIgnoreCase)
                    && WatchedFolderProblem(path, roots) is { } problem)
                {
                    problems.Add(problem);
                }
            }

            if (cleaned.WatchedFolder.Length > 0 && cleaned.AutoImportFolder.Length > 0
                && Path.IsPathFullyQualified(cleaned.WatchedFolder) && Path.IsPathFullyQualified(cleaned.AutoImportFolder)
                && RecycleBinPaths.Overlap(cleaned.WatchedFolder, cleaned.AutoImportFolder))
            {
                problems.Add("The watched folder and the automatic import folder must be two separate folders, not one inside the other.");
            }

            if (cleaned.AutoImportLibrary.Length > 0
                && !string.Equals(cleaned.AutoImportLibrary, current.AutoImportLibrary, StringComparison.OrdinalIgnoreCase)
                && !roots.Any(root => string.Equals(root.Path, cleaned.AutoImportLibrary, StringComparison.OrdinalIgnoreCase)))
            {
                problems.Add($"'{cleaned.AutoImportLibrary}' is not one of your library folders.");
            }

            return problems;
        }

        private static string? WatchedFolderProblem(string path, IEnumerable<RootFolder> roots) =>
            !Path.IsPathFullyQualified(path) ? $"'{path}' is not a full folder path."
            : !Directory.Exists(path) ? $"'{path}' does not exist or cannot be reached."
            : Path.GetPathRoot(path) is { } drive && RecycleBinPaths.IsSameOrInside(drive, path)
                ? $"'{path}' is a whole drive. Choose a folder on it."
            : roots.Any(root => RecycleBinPaths.IsSameOrInside(path, root.Path) || RecycleBinPaths.IsSameOrInside(root.Path, path))
                ? $"'{path}' overlaps a library folder. Choose a folder outside your library."
            : null;

        public async Task<string?> FindOverlappingBinAsync(string libraryPath, CancellationToken ct = default) =>
            (await GetAsync(ct)).RecycleBinPaths.FirstOrDefault(bin => RecycleBinPaths.Overlap(bin, libraryPath));

        public async Task SaveAsync(UpgradeSettings settings, CancellationToken ct = default)
        {
            ArgumentNullException.ThrowIfNull(settings);
            await _writes.WaitAsync(ct);
            try
            {
                var file = SettingsPath;
                Directory.CreateDirectory(Path.GetDirectoryName(file)!);
                var temporary = file + ".tmp";
                await File.WriteAllTextAsync(temporary, JsonSerializer.Serialize(Clean(settings), JsonOptions), ct);
                File.Move(temporary, file, overwrite: true);
            }
            finally
            {
                _writes.Release();
            }
        }

        private static UpgradeSettings Clean(UpgradeSettings settings) => settings with
        {
            RecycleBinPaths = [.. (settings.RecycleBinPaths ?? [])
                .Where(path => !string.IsNullOrWhiteSpace(path))
                .Select(path => path.Trim())
                .Distinct(StringComparer.OrdinalIgnoreCase)],
            // The file can be edited by hand, and a wrong number here must never shorten the keep period.
            RecycleBinCleanupDays = settings.RecycleBinCleanupDays is > 0 and <= UpgradeSettings.MaxCleanupDays
                ? settings.RecycleBinCleanupDays
                : 0,
            MaxActiveDownloads = Math.Clamp(settings.MaxActiveDownloads, 0, UpgradeSettings.MaxActiveDownloadsLimit),
            MaxActiveMissingDownloads = Math.Clamp(settings.MaxActiveMissingDownloads, 0, UpgradeSettings.MaxActiveDownloadsLimit),
            StalledGiveUpHours = Math.Clamp(settings.StalledGiveUpHours, 0, UpgradeSettings.MaxStalledHours),
            StalledPartialGiveUpHours = Math.Clamp(settings.StalledPartialGiveUpHours, 0, UpgradeSettings.MaxStalledHours),
            WatchedFolder = settings.WatchedFolder?.Trim() ?? string.Empty,
            AutoImportFolder = settings.AutoImportFolder?.Trim() ?? string.Empty,
            AutoImportLibrary = settings.AutoImportLibrary?.Trim() ?? string.Empty
        };
    }
}
