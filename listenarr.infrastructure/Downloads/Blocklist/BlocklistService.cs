/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 */

using Listenarr.Infrastructure.Persistence;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Downloads.Blocklist
{
    public class BlocklistService : IBlocklistService
    {
        private readonly ListenArrDbContext _context;
        private readonly ILogger<BlocklistService> _logger;

        public BlocklistService(ListenArrDbContext context, ILogger<BlocklistService> logger)
        {
            _context = context;
            _logger = logger;
        }

        public async Task BlockAsync(
            int audiobookId,
            string releaseIdentifier,
            string title,
            long? size,
            string reason)
        {
            if (string.IsNullOrWhiteSpace(releaseIdentifier))
            {
                return;
            }

            var already = await _context.BlockedReleases.AnyAsync(
                entry => entry.AudiobookId == audiobookId
                    && entry.ReleaseIdentifier == releaseIdentifier);
            if (already)
            {
                return;
            }

            var entry = _context.BlockedReleases.Add(new BlockedRelease
            {
                AudiobookId = audiobookId,
                ReleaseIdentifier = releaseIdentifier,
                Title = title,
                Size = size,
                Reason = reason
            });

            try
            {
                await _context.SaveChangesAsync();
            }
            catch (UniqueConstraintViolationException)
            {
                // The AnyAsync above and this insert are not one operation, and
                // (AudiobookId, ReleaseIdentifier) is uniquely indexed. Two failures observed for
                // the same release in one poll cycle, or a failure racing a retry, both get past
                // the read and the loser's insert violates the index. The row the winner wrote
                // says exactly what this one would have said, so losing the race is the same
                // outcome as finding the entry already there.
                //
                // It has to be caught rather than left to propagate. The only caller is
                // DownloadMonitorService.OnDownloadFailed, which has more failure handling to do
                // after this line, so an exception escaping here abandons that work partway
                // through for what is not an error. DownloadProcessingJobService.EnqueueAsync
                // treats its own unique index the same way.
                entry.State = EntityState.Detached;
                _logger.LogDebug(
                    "Release was already blocked for audiobook {AudiobookId} by a concurrent failure",
                    audiobookId);
                return;
            }

            _logger.LogInformation(
                "Blocked release for audiobook {AudiobookId} so it is not grabbed again: {Reason}",
                audiobookId,
                reason);
        }

        public async Task<IReadOnlyCollection<string>> GetBlockedIdentifiersAsync(int audiobookId)
        {
            return await _context.BlockedReleases
                .Where(entry => entry.AudiobookId == audiobookId)
                .Select(entry => entry.ReleaseIdentifier)
                .ToListAsync();
        }

        public async Task<IReadOnlyList<BlockedRelease>> GetForAudiobookAsync(int audiobookId)
        {
            return await _context.BlockedReleases
                .Where(entry => entry.AudiobookId == audiobookId)
                .OrderByDescending(entry => entry.BlockedAt)
                .ToListAsync();
        }

        public async Task<bool> DeleteAsync(int id)
        {
            var entry = await _context.BlockedReleases
                .FirstOrDefaultAsync(candidate => candidate.Id == id);
            if (entry is null)
            {
                return false;
            }

            _context.BlockedReleases.Remove(entry);
            await _context.SaveChangesAsync();
            _logger.LogInformation(
                "Removed blocklist entry {BlocklistEntryId} for audiobook {AudiobookId}",
                id,
                entry.AudiobookId);
            return true;
        }

        public async Task<int> ClearForAudiobookAsync(int audiobookId)
        {
            var entries = await _context.BlockedReleases
                .Where(entry => entry.AudiobookId == audiobookId)
                .ToListAsync();
            if (entries.Count == 0)
            {
                return 0;
            }

            _context.BlockedReleases.RemoveRange(entries);
            await _context.SaveChangesAsync();
            _logger.LogInformation(
                "Cleared {RemovedCount} blocklist entries for audiobook {AudiobookId}",
                entries.Count,
                audiobookId);
            return entries.Count;
        }

        public async Task<BlocklistPage> GetPageAsync(int offset, int limit, string? search, CancellationToken ct = default)
        {
            offset = Math.Max(0, offset);
            limit = Math.Clamp(limit, 1, 500);
            var entries =
                from entry in _context.BlockedReleases.AsNoTracking()
                join book in _context.Audiobooks.AsNoTracking() on entry.AudiobookId equals book.Id into books
                from book in books.DefaultIfEmpty()
                select new { entry, BookTitle = book != null ? book.Title : null };
            if (!string.IsNullOrWhiteSpace(search))
            {
                var text = search.Trim().ToLower();
                entries = entries.Where(row => row.entry.Title.ToLower().Contains(text)
                    || (row.BookTitle != null && row.BookTitle.ToLower().Contains(text)));
            }

            var total = await entries.CountAsync(ct);
            var rows = await entries
                .OrderByDescending(row => row.entry.BlockedAt)
                .ThenByDescending(row => row.entry.Id)
                .Skip(offset)
                .Take(limit)
                .Select(row => new BlocklistEntryView(
                    row.entry.Id,
                    row.entry.AudiobookId,
                    row.BookTitle,
                    row.entry.Title,
                    row.entry.Size,
                    row.entry.BlockedAt,
                    row.entry.Reason))
                .ToListAsync(ct);
            return new BlocklistPage(rows, total, offset, limit);
        }

        public async Task<int> DeleteManyAsync(IReadOnlyCollection<int> ids, CancellationToken ct = default)
        {
            if (ids.Count == 0)
            {
                return 0;
            }

            var entries = await _context.BlockedReleases.Where(entry => ids.Contains(entry.Id)).ToListAsync(ct);
            _context.BlockedReleases.RemoveRange(entries);
            await _context.SaveChangesAsync(ct);
            _logger.LogInformation("Removed {RemovedCount} blocklist entries", entries.Count);
            return entries.Count;
        }

        public async Task<int> ClearAllAsync(CancellationToken ct = default)
        {
            var entries = await _context.BlockedReleases.ToListAsync(ct);
            _context.BlockedReleases.RemoveRange(entries);
            await _context.SaveChangesAsync(ct);
            _logger.LogInformation("Cleared the blocklist: {RemovedCount} entries", entries.Count);
            return entries.Count;
        }
    }
}
