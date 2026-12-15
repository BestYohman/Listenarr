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
using System.Text.RegularExpressions;

namespace Listenarr.Domain.Audiobooks.Rules
{
    /// <summary>Recognises folders that hold one disc of a book and not a book of their own.</summary>
    public static partial class DiscFolders
    {
        /// <summary>
        /// The folder of the book a file's folder belongs to: the one above for "CD 1" or "Disc 02", or
        /// the same folder for anything else.
        /// </summary>
        public static string BookFolderOf(string folder)
        {
            ArgumentException.ThrowIfNullOrWhiteSpace(folder);
            var trimmed = folder.TrimEnd('/', '\\');
            var separator = trimmed.LastIndexOfAny(['/', '\\']);
            // Directly on a drive there is no folder above, only "E:", which means something else.
            return separator > 0 && trimmed[separator - 1] != ':' && IsDiscName(trimmed[(separator + 1)..])
                ? trimmed[..separator]
                : folder;
        }

        public static bool IsDiscName(string name) => DiscName().IsMatch(name);

        [GeneratedRegex(@"^\s*(?:cd|disc|disk)\s*[-_.#]?\s*\d{1,3}(?:\s*of\s*\d{1,3})?\s*$", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
        private static partial Regex DiscName();
    }
}
