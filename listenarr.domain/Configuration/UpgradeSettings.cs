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

namespace Listenarr.Domain.Configuration
{
    /// <summary>
    /// What happens to the old copy after a better one replaces it, the way Sonarr and Radarr's
    /// recycling bin works. Kept outside the database so a library can move between this fork and
    /// the official build without a schema difference.
    /// </summary>
    public sealed record UpgradeSettings
    {
        public const int MaxCleanupDays = 3650;

        /// <summary>The most that can be entered for either limit on active downloads.</summary>
        public const int MaxActiveDownloadsLimit = 100;

        /// <summary>
        /// Folders that receive replaced audio. Several are allowed because a library can span
        /// drives: the folder on the same drive as the book is used, so nothing is copied across.
        /// Empty leaves the hidden backups beside the book.
        /// </summary>
        public IReadOnlyList<string> RecycleBinPaths { get; init; } = [];

        /// <summary>Days before a replaced copy is deleted for good. Zero keeps it forever.</summary>
        public int RecycleBinCleanupDays { get; init; }

        /// <summary>
        /// Scheduled searches stop looking for upgrades while this many downloads are active, so a large
        /// library is worked through gradually. Zero means no limit.
        /// </summary>
        public int MaxActiveDownloads { get; init; } = 5;

        /// <summary>
        /// The same for books without any files. A whole series or an imported list can ask for hundreds
        /// of them at once. Zero means no limit.
        /// </summary>
        public int MaxActiveMissingDownloads { get; init; } = 10;

        /// <summary>The most hours that can be entered for either stalled torrent limit (30 days).</summary>
        public const int MaxStalledHours = 720;

        /// <summary>
        /// Hours a torrent may sit stalled having received nothing at all before Listenarr gives up on it,
        /// blocklists the release and looks for another. Zero never gives up.
        /// </summary>
        public int StalledGiveUpHours { get; init; } = 6;

        /// <summary>
        /// Hours a partly downloaded torrent may sit stalled, with no seeders connected and no new data, before
        /// Listenarr gives up on it the same way. Zero never gives up.
        /// </summary>
        public int StalledPartialGiveUpHours { get; init; } = 24;

        /// <summary>
        /// A folder where books downloaded by hand arrive. Listenarr imports those that match a missing book.
        /// Empty watches nothing.
        /// </summary>
        public string WatchedFolder { get; init; } = string.Empty;

        /// <summary>Whether a download in the watched folder is deleted once its book is in the library.</summary>
        public bool DeleteImportedFromWatchedFolder { get; init; }

        /// <summary>
        /// A folder whose books are added to the library and imported, also when Listenarr does not know them yet.
        /// Empty turns this off.
        /// </summary>
        public string AutoImportFolder { get; init; } = string.Empty;

        /// <summary>The library folder new books from there go to. Empty is the default one.</summary>
        public string AutoImportLibrary { get; init; } = string.Empty;

        /// <summary>Whether a book in the automatic import folder is deleted once it is in the library.</summary>
        public bool DeleteImportedFromAutoImportFolder { get; init; } = true;
    }
}
