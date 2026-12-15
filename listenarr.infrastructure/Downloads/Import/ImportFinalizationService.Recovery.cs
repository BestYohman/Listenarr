/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 */
using System.Collections.Concurrent;
using System.Text.Json;
using Listenarr.Infrastructure.Persistence;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Downloads.Import
{
    public sealed partial class ImportFinalizationService
    {
        // The service is created per scope, so this is shared to report each stuck swap once.
        private static readonly ConcurrentDictionary<string, bool> Reported = new(StringComparer.Ordinal);

        private static bool SamePath(string left, string right) =>
            string.Equals(left, right, StringComparison.OrdinalIgnoreCase);

        /// <summary>
        /// Finish undoing swaps that were cut off. One that cannot be undone yet keeps its record and is
        /// tried again later: a late drive or a locked file for one book must not stop the whole library.
        /// </summary>
        public async Task RecoverReplacementsAsync(CancellationToken ct)
        {
            await using var db = await dbFactory.CreateDbContextAsync(ct);
            var jobs = await db.DownloadProcessingJobs
                .Where(job => job.Status != ProcessingJobStatus.Completed)
                .ToListAsync(ct);
            foreach (var job in jobs)
            {
                if (!job.TryGetJobDataString(Pending, out var journal)) continue;
                try
                {
                    await RecoverAsync(db, job, journal, ct);
                    logger?.LogInformation("Put back the original files after an interrupted replacement (job {JobId})", job.Id);
                }
                catch (Exception ex) when (ex is not (OperationCanceledException or OutOfMemoryException or StackOverflowException))
                {
                    if (Reported.TryAdd(job.Id, true))
                    {
                        logger?.LogError(ex,
                            "An interrupted replacement could not be undone yet (job {JobId}). Only that book is affected, its files are kept, and this is tried again every few minutes",
                            job.Id);
                    }
                }
            }
        }

        private static async Task RecoverAsync(
            ListenArrDbContext db,
            DownloadProcessingJob job,
            string journal,
            CancellationToken ct)
        {
            var swap = JsonSerializer.Deserialize<Swap>(journal) ?? throw Review("Missing replacement intent.");
            var bookExists = await db.Audiobooks.AnyAsync(book => book.Id == swap.Book, ct);
            // The files come first. Whatever the library records say now, putting the originals back
            // never overwrites anything, and leaving them hidden would lose them.
            if (bookExists || !NothingLeft(swap))
            {
                await RollbackAsync(swap);
            }

            job.JobData.Remove(Pending);
            await db.SaveChangesAsync(ct);
        }

        // A deleted book can have taken its folder along. An unplugged drive looks the same, so the
        // folder above must be visible before believing it.
        private static bool NothingLeft(Swap swap) =>
            (Directory.Exists(swap.Root) || Directory.Exists(Path.GetDirectoryName(Path.TrimEndingDirectorySeparator(swap.Root))))
            && !swap.Old.Any(original => File.Exists(original.Path)
                || File.Exists(Path.Combine(Path.GetDirectoryName(original.Path)!, original.Temporary)));

        private static async Task RollbackAsync(Swap swap)
        {
            foreach (var member in swap.Incoming.Concat(swap.Old))
            {
                ValidatePath(swap.Root, member.Path);
                if (!member.Temporary.StartsWith(".listenarr-upgrade-", StringComparison.Ordinal) ||
                    Path.GetFileName(member.Temporary) != member.Temporary)
                    throw Review("Invalid recovery name.");
            }

            // One damaged or missing file must not keep the rest of the book hidden.
            List<Exception> problems = [];
            foreach (var original in swap.Old)
            {
                await AttemptAsync(() => RestoreAsync(swap, original), problems);
            }

            foreach (var next in swap.Incoming)
            {
                await AttemptAsync(() => DiscardAsync(swap, next), problems);
            }

            if (problems.Count > 0)
            {
                throw new AggregateException("Not every file could be put back.", problems);
            }
        }

        // Left when the PC went off while a new file was still being copied in. Each is only a copy of a
        // file that is still in the download, so nothing is lost with it.
        private static void RemoveAbandonedParts(IReadOnlyList<UpgradeFile> files)
        {
            foreach (var folder in files.Select(file => Path.GetDirectoryName(file.Destination)!).Distinct(StringComparer.Ordinal)
                .Where(Directory.Exists))
            {
                foreach (var part in Directory.GetFiles(folder, ".listenarr-upgrade-*.part"))
                {
                    File.Delete(part);
                }
            }
        }

        private static async Task AttemptAsync(Func<Task> step, List<Exception> problems)
        {
            try
            {
                await step();
            }
            catch (Exception ex) when (ex is not (OutOfMemoryException or StackOverflowException))
            {
                problems.Add(ex);
            }
        }

        private static async Task RestoreAsync(Swap swap, Member original)
        {
            using var parent = Parent(original.Path);
            using var backup = parent.TryOpenExistingFile(original.Temporary, true);
            if (backup == null)
            {
                using var visible = parent.OpenExistingFile(Path.GetFileName(original.Path), false);
                await VerifyAsync(visible, original, CancellationToken.None);
                return;
            }

            await VerifyAsync(backup, original, CancellationToken.None);
            if (swap.Incoming.FirstOrDefault(next => SamePath(next.Path, original.Path)) is { } successor)
            {
                await WithdrawAsync(successor);
            }
            backup.MoveTo(parent, Path.GetFileName(original.Path));
            await VerifyAsync(backup, original, CancellationToken.None);
        }

        private static async Task DiscardAsync(Swap swap, Member next)
        {
            using var parent = Parent(next.Path);
            using var staged = parent.TryOpenExistingFile(next.Temporary, true);
            if (staged != null)
            {
                await VerifyAsync(staged, next, CancellationToken.None);
                staged.Delete();
            }
            else if (!swap.Old.Any(original => SamePath(original.Path, next.Path)))
            {
                await WithdrawAsync(next);
            }
        }

        /// <summary>Take a published new file away again, keeping it aside unless its source still exists.</summary>
        private static async Task WithdrawAsync(Member next)
        {
            using var parent = Parent(next.Path);
            using var published = parent.TryOpenExistingFile(Path.GetFileName(next.Path), true);
            if (published == null) return;
            await VerifyAsync(published, next, CancellationToken.None);
            if (await SourceStillPresentAsync(next)) published.Delete();
            else published.MoveTo(parent, next.Temporary + ".rollback");
        }

        private static async Task<bool> SourceStillPresentAsync(Member member)
        {
            if (member.Source == null) return false;
            try
            {
                using var parent = Parent(member.Source);
                using var source = parent.TryOpenExistingFile(Path.GetFileName(member.Source), false);
                return source != null && await source.MatchesAsync(member.Length, member.Digest, CancellationToken.None);
            }
            catch (Exception ex) when (ex is IOException or System.ComponentModel.Win32Exception or UnauthorizedAccessException)
            {
                return false;
            }
        }
    }
}
