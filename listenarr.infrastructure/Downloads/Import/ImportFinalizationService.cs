/*
 * Listenarr - Audiobook Management System
 * Copyright (C) 2024-2026 Listenarr Contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published
 * by the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 */
using System.Text.Json;
using Listenarr.Application.Common.Exceptions;
using Listenarr.Domain.Common;
using static Listenarr.Infrastructure.FileSystem.PinnedDirectoryCreation;
using Listenarr.Infrastructure.Persistence;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Downloads.Import
{
    public sealed partial class ImportFinalizationService(
        IDbContextFactory<ListenArrDbContext> dbFactory,
        INotificationService notificationService,
        IAudiobookFilePathIdentityResolver identities,
        ILogger<ImportFinalizationService>? logger = null) : IImportFinalizationService
    {
        // Called under the library and book mutation locks. The replacement
        // intent and the import checkpoint must never commit independently.
        private const string Pending = DownloadProcessingJob.PendingSwapKey;
        private sealed record Member(string Path, string Temporary, long Length, string Digest, string? Identity, string? Source = null);
        private sealed record Swap(int Book, string Root, Member[] Old, Member[] Incoming);

        private static PinnedDirectoryAnchor Parent(string path) =>
            OpenPinnedHierarchyNoFollow(Path.GetDirectoryName(path)!, createMissing: false);

        // Nothing found here is the release's fault, so it is tried again rather than blocklisted.
        private static ApplicationConflictException Review(string reason) =>
            new(ReplacementOutcome.Retry, reason);

        private static void ValidatePath(string root, string path)
        {
            var relative = Path.GetRelativePath(root, path);
            if (!Path.IsPathFullyQualified(path) || !Path.IsPathFullyQualified(root) ||
                // "...And Ladies of the Club" is a name inside the folder; only a ".." step leaves it.
                Path.IsPathRooted(relative) || (relative == ".." || relative.StartsWith(".." + Path.DirectorySeparatorChar, StringComparison.Ordinal) || relative.StartsWith(".." + Path.AltDirectorySeparatorChar, StringComparison.Ordinal)) ||
                !FileUtils.IsAudioFile(path))
                throw Review("Replacement audio must be inside the audiobook directory.");
        }

        private static bool MatchesGeneration(PinnedFileEntry file, string expected)
        {
            if (file.MatchesObjectIdentity(expected)) return true;
            if (!OperatingSystem.IsWindows()) return false;

            // NTFS tunneling can restore a previous creation timestamp when a
            // destination name is reused on retry. Compare volume + 128-bit file
            // ID and still require the exact digest and length in VerifyAsync.
            var before = expected.Split(':');
            var after = file.GetObjectIdentity().Split(':');
            return before.Length == 5 && after.Length == 5 && before[0] == "windows" &&
                before.Take(4).SequenceEqual(after.Take(4), StringComparer.Ordinal);
        }

        private static async Task VerifyAsync(PinnedFileEntry file, Member member, CancellationToken ct)
        {
            if (!file.VisiblePathMatches() ||
                member.Identity != null && !MatchesGeneration(file, member.Identity) ||
                !await file.MatchesAsync(member.Length, member.Digest, ct))
                throw Review("A file changed during replacement. Manual recovery required.");
        }

        private static async Task<Member> StageAsync(UpgradeFile input, string temporary, IReadOnlyCollection<Member> old, CancellationToken ct)
        {
            using var source = Parent(input.Source);
            using var original = source.OpenExistingFile(Path.GetFileName(input.Source), false);
            using var parent = Parent(input.Destination);
            using var occupied = parent.TryOpenExistingFile(Path.GetFileName(input.Destination), false);
            if (occupied != null && !old.Any(member => SamePath(member.Path, input.Destination))) throw Review("Replacement destination is occupied.");
            using var part = parent.CreateNewFile(temporary);
            try
            {
                await using (var read = original.OpenReadStream(131072, false))
                await using (var write = part.OpenWriteStream(131072, false))
                {
                    await read.CopyToAsync(write, ct);
                    write.Flush(true);
                }
                var member = new Member(input.Destination, temporary, input.Proof.Length, input.Proof.Sha256,
                    part.GetObjectIdentity(), input.Source);
                await VerifyAsync(part, member, ct);
                return member;
            }
            catch
            {
                if (part.VisiblePathMatches()) part.Delete();
                throw;
            }
        }

        private static async Task RenameAsync(Member m, bool toTemporary, CancellationToken ct)
        {
            using var parent = Parent(m.Path);
            var leaf = Path.GetFileName(m.Path);
            using var file = parent.OpenExistingFile(toTemporary ? leaf : m.Temporary, true);
            await VerifyAsync(file, m, ct);
            file.MoveTo(parent, toTemporary ? m.Temporary : leaf);
            await VerifyAsync(file, m, ct);
        }

        public async Task ReplaceReleaseAsync(Audiobook book, DownloadProcessingJob job,
            IReadOnlyList<UpgradeFile> files, IReadOnlyList<UpgradeFile> originals, CancellationToken ct)
        {
            var root = book.BasePath!;
            var id = Guid.NewGuid().ToString("N");
            foreach (var f in originals.Concat(files)) ValidatePath(root, f.Destination);
            var old = originals.Select((f, i) => new Member(f.Source, $".listenarr-upgrade-{id}-{i}.bak",
                f.Proof.Length, f.Proof.Sha256, f.Proof.OperationLocalPhysicalObjectIdentity)).ToArray();
            var staged = new List<Member>();
            await using var db = await dbFactory.CreateDbContextAsync(ct);
            var current = await db.DownloadProcessingJobs.SingleAsync(j => j.Id == job.Id, ct);
            if (current.TryGetJobDataString(Pending, out var unfinished))
            {
                // An earlier attempt could not put everything back. Nothing new starts until it has.
                await RecoverAsync(db, current, unfinished, ct);
                job.JobData.Remove(Pending);
            }
            if (current.Status != ProcessingJobStatus.Processing || current.HasCheckpoint("FilesImported") ||
                !await db.Downloads.AnyAsync(d => d.Id == current.DownloadId && d.AudiobookId == book.Id &&
                    d.Status == DownloadStatus.ImportPending, ct))
                throw Review("Replacement no longer belongs to an active import.");
            RemoveAbandonedParts(files);
            var prepared = false;
            try
            {
                var required = files.Sum(f => f.Proof.Length);
                var volume = DriveInfo.GetDrives().Where(d => (Path.TrimEndingDirectorySeparator(root) + Path.DirectorySeparatorChar).StartsWith(
                    d.RootDirectory.FullName.TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar,
                    StringComparison.Ordinal)).MaxBy(d => d.Name.Length);
                if (volume != null && volume.AvailableFreeSpace < required)
                    throw new IOException("Insufficient staging space.");
                foreach (var f in files)
                    staged.Add(await StageAsync(f, $".listenarr-upgrade-{id}-{staged.Count}.part", old, ct));
                var swap = new Swap(book.Id, root, old, staged.ToArray());
                var json = JsonSerializer.Serialize(swap);
                current.JobData[Pending] = json;
                await db.SaveChangesAsync(ct);
                prepared = true;
                job.JobData[Pending] = json;

                var persisted = await db.Audiobooks.Include(b => b.QualityProfile).Include(b => b.Files).SingleAsync(b => b.Id == book.Id, ct);
                if (persisted.BasePath != root || persisted.QualityProfileId != book.QualityProfileId ||
                    JsonSerializer.Serialize(persisted.QualityProfile?.Qualities) != JsonSerializer.Serialize(book.QualityProfile?.Qualities) ||
                    !persisted.Files!.Select(f => (f.Id, f.Path)).OrderBy(f => f.Id)
                        .SequenceEqual(book.Files!.Select(f => (f.Id, f.Path)).OrderBy(f => f.Id)))
                    throw Review("Library membership changed during staging.");

                foreach (var member in old) await RenameAsync(member, true, ct);
                foreach (var member in staged) await RenameAsync(member, false, ct);
                foreach (var member in staged)
                {
                    using var parent = Parent(member.Path);
                    using var published = parent.OpenExistingFile(Path.GetFileName(member.Path), false);
                    await VerifyAsync(published, member, ct);
                }

                // Reading whole books takes minutes, so it is done before the database is locked. The
                // journal covers a crash in between.
                await using var tx = await db.Database.BeginTransactionAsync(ct);
                // Saved separately because a new file may take over the name its predecessor had.
                db.AudiobookFiles.RemoveRange(persisted.Files!);
                await db.SaveChangesAsync(ct);
                foreach (var f in files)
                {
                    var identity = await identities.ResolveAsync(book, f.Destination, ct);
                    if (identity.State != PathIdentityState.Valid) throw Review("Replacement identity unavailable.");
                    var m = f.Metadata;
                    var row = new AudiobookFile
                    {
                        AudiobookId = book.Id,
                        Source = "download",
                        Size = f.Proof.Length,
                        DurationSeconds = m.Duration.TotalSeconds,
                        Format = m.Format,
                        Container = m.Container,
                        Codec = m.Codec,
                        Bitrate = m.BitRate,
                        SampleRate = m.SampleRate,
                        Channels = m.Channels
                    };
                    row.ApplyPathIdentity(f.Destination, identity);
                    db.AudiobookFiles.Add(row);
                }
                persisted.FilePath = files[0].Destination;
                persisted.FileSize = required;
                current.JobData.Remove(Pending);
                current.JobData[Download.SourceRetainedMetadataKey] = true;
                current.SetCheckpoint("FilesImported", files.Count);
                current.SetCheckpoint("ReleaseUpgraded");
                db.History.Add(new History
                {
                    AudiobookId = book.Id,
                    AudiobookTitle = book.Title,
                    DownloadId = job.DownloadId.ToUpperInvariant(),
                    Timestamp = DateTime.UtcNow,
                    EventType = "ReleaseUpgraded",
                    Source = "DownloadImport",
                    Outcome = HistoryOutcome.Succeeded,
                    Message = "Previous release retained as recoverable backups.",
                    Data = json
                });
                await db.SaveChangesAsync(ct);
                await tx.CommitAsync(ct);
                job.JobData.Remove(Pending);
                job.JobData[Download.SourceRetainedMetadataKey] = true;
                job.SetCheckpoint("FilesImported", files.Count);
                job.SetCheckpoint("ReleaseUpgraded");
            }
            catch (Exception ex) when (ex is not (OutOfMemoryException or StackOverflowException))
            {
                if (prepared)
                {
                    await using var verify = await dbFactory.CreateDbContextAsync();
                    var saved = await verify.DownloadProcessingJobs.SingleAsync(j => j.Id == job.Id);
                    if (saved.HasCheckpoint("FilesImported"))
                    {
                        job.JobData = saved.JobData;
                        return;
                    }
                    if (!saved.JobData.ContainsKey(Pending)) throw Review("Missing recovery journal.");
                    try
                    {
                        await RollbackAsync(new Swap(book.Id, root, old, staged.ToArray()));
                    }
                    catch (Exception undo) when (undo is not (OutOfMemoryException or StackOverflowException))
                    {
                        // The record stays, and the recovery worker finishes this once the file is free.
                        throw new ApplicationConflictException(ReplacementOutcome.Retry,
                            "The original files could not all be put back yet. Listenarr will keep trying.", undo);
                    }
                    saved.JobData.Remove(Pending);
                    await verify.SaveChangesAsync();
                    job.JobData.Remove(Pending);
                }
                else if ((await TryRollbackAsync(new Swap(book.Id, root, [], staged.ToArray()))).Problems.Count > 0)
                {
                    // Copies that could not be removed again only take up space.
                    logger?.LogWarning("Temporary copies for '{Title}' could not be removed yet", book.Title);
                }
                if (ex is ApplicationConflictException or OperationCanceledException) throw;
                throw new ApplicationConflictException(ReplacementOutcome.Retry, "Release replacement failed. Original files preserved.", ex);
            }
        }

        public async Task SkipQualityAsync(
            string jobId,
            string correlationId,
            IReadOnlyCollection<ImportResult> results,
            CancellationToken ct)
        {
            if (!ImportResult.AllQualitySkipped(results))
            {
                throw new InvalidOperationException("Quality rejection requires an entirely skipped batch.");
            }

            await using var db = await dbFactory.CreateDbContextAsync(ct);
            await using var transaction = db.Database.IsRelational()
                ? await db.Database.BeginTransactionAsync(ct)
                : null;
            var job = await db.DownloadProcessingJobs.FindAsync([jobId], ct)
                ?? throw new InvalidOperationException($"Import job {jobId} no longer exists");
            if (job.HasCheckpoint(HistoryEvents.QualitySkipped))
            {
                return;
            }

            var download = await db.Downloads.FindAsync([job.DownloadId], ct)
                ?? throw new InvalidOperationException($"Download {job.DownloadId} no longer exists");
            if (job.HasCheckpoint("FilesImported") || job.Status != ProcessingJobStatus.Processing ||
                download.Status != DownloadStatus.ImportPending)
            {
                throw new InvalidOperationException($"Import job {jobId} is no longer eligible for quality rejection.");
            }

            var now = DateTime.UtcNow;
            void Record(string kind, string title, string? reason) => db.History.Add(new History
            {
                AudiobookId = download.AudiobookId,
                AudiobookTitle = download.Title,
                SourceTitle = title,
                DownloadId = download.Id.ToUpperInvariant(),
                DownloadClientId = download.DownloadClientId,
                EventType = kind,
                Outcome = HistoryOutcome.Skipped,
                Source = "DownloadImport",
                Message = reason,
                Timestamp = now,
                CorrelationId = correlationId
            });

            foreach (var result in results)
            {
                Record(HistoryEvents.FileSkipped, Path.GetFileName(result.SourcePath) ?? download.Title, result.Message);
            }

            var reason = results.First().Message;
            Record(HistoryEvents.QualitySkipped, download.Title, reason);
            download.SetStatus(DownloadStatus.QualitySkipped);
            download.AddBlockMessage(reason ?? "The new copy is not better than the existing one.");
            download.Metadata.Remove(Download.ReplacementApprovedMetadataKey);
            download.SetMetadata(Download.ReplacementReviewMetadataKey, Download.FileSignature(
                await db.AudiobookFiles.Where(file => file.AudiobookId == download.AudiobookId).Select(file => file.Id).ToListAsync(ct)));
            download.ActiveAudiobookDeduplicationKey = null;
            download.SetMetadata(Download.SourceRetainedMetadataKey, true);
            job.JobData[Download.SourceRetainedMetadataKey] = true;
            job.SetCheckpoint(HistoryEvents.QualitySkipped, reason);
            job.MarkAsCompleted();
            job.ActiveDeduplicationKey = null;

            await db.SaveChangesAsync(ct);
            if (transaction != null)
            {
                await transaction.CommitAsync(ct);
            }
        }

        public async Task FinalizeAsync(
            string jobId,
            string downloadId,
            int audiobookId,
            string title,
            string downloadClientId,
            string correlationId,
            bool? sourceRetained,
            Dictionary<string, object>? details = null,
            CancellationToken ct = default)
        {
            await using var db = await dbFactory.CreateDbContextAsync(ct);
            var job = await db.DownloadProcessingJobs.FindAsync([jobId], ct)
                ?? throw new InvalidOperationException($"Import job {jobId} no longer exists");
            var download = await db.Downloads.FindAsync([downloadId], ct)
                ?? throw new InvalidOperationException($"Download {downloadId} no longer exists");

            if (job.Status == ProcessingJobStatus.Completed && download.Status == DownloadStatus.Moved)
            {
                return;
            }

            if (!job.HasCheckpoint("FilesImported") ||
                !job.HasCheckpoint("ClientMarkedImported") ||
                !job.HasCheckpoint("ScanEnqueued"))
            {
                throw new InvalidOperationException($"Import job {jobId} cannot be finalized before all checkpoints complete");
            }

            var durableDetails = details == null
                ? new Dictionary<string, object>()
                : new Dictionary<string, object>(details);
            durableDetails["SourceRetentionKnown"] = sourceRetained.HasValue;
            if (sourceRetained.HasValue)
            {
                durableDetails[Download.SourceRetainedMetadataKey] = sourceRetained.Value;
            }

            var alreadyRecorded = await db.History.AnyAsync(
                h => h.CorrelationId == correlationId &&
                     h.EventType == HistoryEvents.Imported &&
                     h.Outcome == HistoryOutcome.Succeeded,
                ct);
            if (!alreadyRecorded)
            {
                db.History.Add(new History
                {
                    AudiobookId = audiobookId,
                    AudiobookTitle = title,
                    SourceTitle = title,
                    DownloadId = downloadId.ToUpperInvariant(),
                    DownloadClientId = downloadClientId,
                    EventType = HistoryEvents.Imported,
                    Outcome = HistoryOutcome.Succeeded,
                    Source = "DownloadImport",
                    Message = "Download import committed",
                    Timestamp = DateTime.UtcNow,
                    CorrelationId = correlationId,
                    Data = JsonSerializer.Serialize(durableDetails)
                });
            }

            download.Imported();
            download.ActiveAudiobookDeduplicationKey = null;
            download.LastImportedAt = DateTime.UtcNow;
            if (sourceRetained.HasValue)
            {
                download.SetMetadata(Download.SourceRetainedMetadataKey, sourceRetained.Value);
            }
            else
            {
                download.Metadata.Remove(Download.SourceRetainedMetadataKey);
            }
            job.MarkAsCompleted();
            job.ActiveDeduplicationKey = null;
            job.SetCheckpoint("ImportCommitted");

            await db.SaveChangesAsync(ct);

            // The Moved status is written here rather than through the download service, so its
            // status-change hook never sees this transition. Announce completion only once the
            // files and library records are committed; a repeat call returns above and stays quiet.
            await notificationService.OnDownloadImportedAsync(download);
        }
    }
}
