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

            using var scope = scopeFactory.CreateScope();
            var roots = await scope.ServiceProvider.GetRequiredService<IRootFolderRepository>().GetAllAsync();
            foreach (var path in Clean(settings).RecycleBinPaths)
            {
                if (!Path.IsPathFullyQualified(path))
                {
                    problems.Add($"'{path}' is not a full folder path.");
                }
                else if (!Directory.Exists(path))
                {
                    problems.Add($"'{path}' does not exist or cannot be reached.");
                }
                else if (roots.Any(root => IsSameOrInside(path, root.Path)))
                {
                    // A library scan would import the replaced copies again.
                    problems.Add($"'{path}' is inside a library folder. Choose a folder outside your library.");
                }
            }

            return problems;
        }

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
                .Distinct(StringComparer.OrdinalIgnoreCase)]
        };

        private static bool IsSameOrInside(string path, string root)
        {
            if (string.IsNullOrWhiteSpace(root) || !Path.IsPathFullyQualified(root))
            {
                return false;
            }

            // Ignoring case can only refuse more, which is the safe direction here.
            var relative = Path.GetRelativePath(
                Path.GetFullPath(root).ToUpperInvariant(),
                Path.GetFullPath(path).ToUpperInvariant());
            return relative == "." || !Path.IsPathRooted(relative)
                && relative != ".."
                && !relative.StartsWith(".." + Path.DirectorySeparatorChar, StringComparison.Ordinal);
        }
    }
}
