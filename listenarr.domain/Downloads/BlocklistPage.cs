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
namespace Listenarr.Domain.Downloads
{
    /// <summary>One blocked release as the Blocklist page lists it, with the book it was blocked for.</summary>
    public sealed record BlocklistEntryView(
        int Id,
        int AudiobookId,
        string? AudiobookTitle,
        string Title,
        long? Size,
        DateTime BlockedAt,
        string Reason);

    /// <summary>A page of the blocklist, newest first, and how many entries match in all.</summary>
    public sealed record BlocklistPage(IReadOnlyList<BlocklistEntryView> Records, int Total, int Offset, int Limit);
}
