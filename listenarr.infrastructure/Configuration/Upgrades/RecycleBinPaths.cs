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

namespace Listenarr.Infrastructure.Configuration.Upgrades
{
    /// <summary>Keeps the recycle bin and the library apart, so cleaning one can never reach the other.</summary>
    public static class RecycleBinPaths
    {
        /// <summary>The subfolder Listenarr keeps to inside a bin, which may be shared with other tools.</summary>
        public const string FolderName = "Listenarr";

        /// <summary>
        /// Whether a bin and a library folder overlap: the bin is inside the library, where a scan would
        /// import the old copies again, or the library is inside the part of the bin that gets emptied.
        /// </summary>
        public static bool Overlap(string bin, string libraryRoot) =>
            IsSameOrInside(bin, libraryRoot) || IsSameOrInside(libraryRoot, Path.Combine(bin, FolderName));

        public static bool IsSameOrInside(string path, string folder)
        {
            if (string.IsNullOrWhiteSpace(path) || string.IsNullOrWhiteSpace(folder)
                || !Path.IsPathFullyQualified(path) || !Path.IsPathFullyQualified(folder))
            {
                return false;
            }

            // Ignoring case can only refuse more, which is the safe direction here.
            var relative = Path.GetRelativePath(Resolve(folder).ToUpperInvariant(), Resolve(path).ToUpperInvariant());
            return relative == "." || !Path.IsPathRooted(relative)
                && relative != ".."
                && !relative.StartsWith(".." + Path.DirectorySeparatorChar, StringComparison.Ordinal)
                || IsReachedAnotherWay(path, folder);
        }

        // Z:\Books and \\nas\media\Books can be one folder. Only the file system knows.
        private static bool IsReachedAnotherWay(string path, string folder)
        {
            if (FolderIdentity.Of(folder) is not { } identity)
            {
                return false;
            }

            for (var current = Path.GetFullPath(path); !string.IsNullOrEmpty(current); current = Path.GetDirectoryName(current))
            {
                if (FolderIdentity.Of(current) == identity)
                {
                    return true;
                }
            }

            return false;
        }

        /// <summary>The real location of a folder, following any link or junction along the way.</summary>
        private static string Resolve(string path)
        {
            var full = Path.GetFullPath(path);
            // Windows accepts the same folder written with a device prefix.
            if (OperatingSystem.IsWindows() && full.StartsWith(@"\\?\", StringComparison.Ordinal))
            {
                full = full.StartsWith(@"\\?\UNC\", StringComparison.OrdinalIgnoreCase)
                    ? @"\\" + full[8..]
                    : full[4..];
            }

            var root = Path.GetPathRoot(full) ?? string.Empty;
            var current = root;
            foreach (var name in full[root.Length..].Split(
                [Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar], StringSplitOptions.RemoveEmptyEntries))
            {
                current = Path.Combine(current, name);
                try
                {
                    if (new DirectoryInfo(current).ResolveLinkTarget(returnFinalTarget: true) is { } target)
                    {
                        current = target.FullName;
                    }
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
                {
                    // Not there, or not readable: the written path is the best there is.
                }
            }

            return Path.TrimEndingDirectorySeparator(current);
        }
    }
}
