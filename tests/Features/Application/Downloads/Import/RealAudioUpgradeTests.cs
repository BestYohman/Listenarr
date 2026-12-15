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
using System.Diagnostics;
using System.Security.Cryptography;
using System.Text.Json;
using Listenarr.Application.Common.Exceptions;
using Listenarr.Infrastructure.Downloads.Import;
using Listenarr.Infrastructure.Ffmpeg.Metadata;
using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Application.Downloads.Import
{
    /// <summary>
    /// The whole path of an upgrade on real files: ffprobe measures them, the profile compares them, the
    /// swap replaces them and the old copy ends in the recycle bin.
    /// </summary>
    [Trait("Name", nameof(RealAudioUpgradeTests))]
    [Trait("Category", "Downloads")]
    public sealed class RealAudioUpgradeTests : BaseTests
    {
        private string _library = string.Empty;
        private Audiobook _book = null!;

        public override async Task InitializeAsync()
        {
            var metadata = new Mock<IMetadataService>();
            metadata.Setup(service => service.ExtractFileMetadataAsync(It.IsAny<string>()))
                .Returns((string path) => Task.FromResult<AudioMetadata?>(Probe(path)));
            await InitWithSqliteDatabaseAsync(builder => builder.WithSingleton<IMetadataService>(metadata.Object));
            await AddAuthorizedRootAsync(FileService.GetTempPath());
            await _applicationSettingsRepository.SaveAsync(new ApplicationSettings
            {
                OutputPath = FileService.GetTempPath(),
                EnableMetadataProcessing = true,
                CompletedFileAction = FileAction.Copy
            });
            _library = FileService.GetTempDirectory("real-audio-book");
            var profile = await _qualityProfileRepository.AddAsync(new QualityProfile
            {
                Name = "Real audio",
                CutoffQuality = "MP3 320kbps",
                Qualities =
                [
                    new() { Quality = "MP3 320kbps", Priority = 0 },
                    new() { Quality = "MP3 128kbps", Priority = 1 },
                    new() { Quality = "MP3 64kbps", Priority = 2 }
                ]
            });
            _book = await _audiobookRepository.AddAsync(new AudiobookBuilder()
                .WithTitle("Upgrade Test").WithBasePath(_library).WithQualityProfile(profile).Build());
        }

        [FfprobeFact]
        public async Task ABetterCopyReplacesTheOldOneAndAWorseOneIsSkipped()
        {
            var old = Download(64);
            Assert.All(await ImportAsync(old), result => Assert.True(result.Success, result.Message));
            var names = AudioNames();
            Assert.Equal(2, names.Length);

            var better = Download(128);
            Assert.All(await ImportAsync(better, await JobAsync("better")), result => Assert.True(result.Success, result.Message));

            // Same names, so nothing that remembers the book's files has to start again.
            Assert.Equal(names, AudioNames());
            Assert.Equal(better.Select(Digest), AudioPaths().Select(Digest));
            var files = await _audiobookFileRepository.GetByAudiobookIdAsync(_book.Id);
            Assert.All(files, file => Assert.InRange(file.Bitrate ?? 0, 127000, 129000));
            Assert.Equal(2, Directory.GetFiles(_library, "*.bak").Length);

            var bin = FileService.GetTempDirectory("real-audio-bin");
            await RecycleAsync(bin);
            Assert.Empty(Directory.GetFiles(_library, "*.bak"));
            Assert.Equal(
                old.Select(Digest).Order(),
                Directory.GetFiles(bin, "*.mp3", SearchOption.AllDirectories).Select(Digest).Order());

            var worse = await ImportAsync(Download(64), await JobAsync("worse"));
            Assert.True(ImportResult.AllQualitySkipped(worse), string.Join("; ", worse.Select(result => result.Message)));
            Assert.Equal(better.Select(Digest), AudioPaths().Select(Digest));
        }

        [FfprobeFact]
        public async Task AnInterruptedFirstImportIsFinishedRatherThanComparedWithItself()
        {
            var parts = Download(64);
            Assert.True(Assert.Single(await ImportAsync([parts[0]], await JobAsync("first", complete: true), firstImportFiles: 2)).Success);

            var compared = await ImportAsync(parts, await JobAsync("compared", complete: true));
            Assert.True(ImportResult.AllQualitySkipped(compared));
            Assert.Single(AudioPaths());

            var finished = await ImportAsync(parts, await JobAsync("finished"), firstImportFiles: 2);

            Assert.All(finished, result => Assert.True(result.Success, result.Message));
            Assert.Equal(parts.Select(Digest), AudioPaths().Select(Digest));
            Assert.Empty(Directory.GetFiles(_library, "*.bak"));
        }

        [FfprobeFact]
        public async Task ACopyThatArrivedFromElsewhereIsComparedAndNotAddedTo()
        {
            var own = Download(128);
            Assert.All(await ImportAsync(own), result => Assert.True(result.Success, result.Message));
            var late = Download(64);
            var job = await JobAsync("late");

            var results = await _provider.GetRequiredService<IDownloadImportService>().ImportDownloadFilesAsync(
                _book,
                [.. late],
                options: new DownloadImportOptions(
                    ProcessingJob: job,
                    FirstImportFileCount: 2,
                    FirstImportSources: [.. late.Select(path => new ImportSourceFile(path, new FileInfo(path).Length))]));

            Assert.True(ImportResult.AllQualitySkipped(results), string.Join("; ", results.Select(result => result.Message)));
            Assert.Equal(own.Select(Digest), AudioPaths().Select(Digest));
        }

        [FfprobeFact]
        public async Task ADifferentNarratorIsHeld()
        {
            Assert.All(await ImportAsync(Download(64)), result => Assert.True(result.Success, result.Message));
            var other = Download(128);
            foreach (var path in other)
            {
                using var tags = TagLib.File.Create(path);
                tags.Tag.Composers = ["Stephen Fry"];
                tags.Save();
            }

            var stop = await Assert.ThrowsAsync<ApplicationConflictException>(async () =>
                await ImportAsync(other, await JobAsync("other-narrator")));

            Assert.Equal(ReplacementOutcome.Review, stop.Code);
            Assert.Contains("narrator", stop.Message, StringComparison.Ordinal);
        }

        [Fact]
        public async Task OneSwapThatCannotBeUndoneDoesNotStopTheOthers()
        {
            var stuck = await SwapLeftBehindAsync("stuck", Path.Join(_library, "unplugged"), hiddenCopy: false);
            var fine = await SwapLeftBehindAsync("fine", _library, hiddenCopy: true);

            await _provider.GetRequiredService<IImportFinalizationService>().RecoverReplacementsAsync(CancellationToken.None);

            Assert.Equal("original audio", await File.ReadAllTextAsync(Path.Join(_library, "Book.mp3")));
            Assert.Empty(Directory.GetFiles(_library, "*.bak"));
            Assert.False((await _downloadProcessingJobRepository.GetByIdAsync(fine))!.JobData.ContainsKey(DownloadProcessingJob.PendingSwapKey));
            Assert.True((await _downloadProcessingJobRepository.GetByIdAsync(stuck))!.JobData.ContainsKey(DownloadProcessingJob.PendingSwapKey));

            // The record is the only thing that knows where the originals are, so it outlives old jobs.
            await _provider.GetRequiredService<IDownloadProcessingJobService>().CleanupOldJobsAsync(retentionDays: 7);
            Assert.NotNull(await _downloadProcessingJobRepository.GetByIdAsync(stuck));
            Assert.Null(await _downloadProcessingJobRepository.GetByIdAsync(fine));
        }

        [Fact]
        public async Task ASwapFollowsItsBookToAnotherPath()
        {
            var moved = await SwapLeftBehindAsync("moved", Path.Join(_library, "old-drive"), hiddenCopy: false);
            await File.WriteAllTextAsync(Path.Join(_library, ".listenarr-upgrade-moved-0.bak"), "original audio");

            await _provider.GetRequiredService<IImportFinalizationService>().RecoverReplacementsAsync(CancellationToken.None);

            Assert.Equal("original audio", await File.ReadAllTextAsync(Path.Join(_library, "Book.mp3")));
            Assert.Empty(Directory.GetFiles(_library, "*.bak"));
            Assert.False((await _downloadProcessingJobRepository.GetByIdAsync(moved))!.JobData.ContainsKey(DownloadProcessingJob.PendingSwapKey));
        }

        private async Task<string> SwapLeftBehindAsync(string id, string root, bool hiddenCopy)
        {
            const string contents = "original audio";
            var temporary = $".listenarr-upgrade-{id}-0.bak";
            if (hiddenCopy)
            {
                await File.WriteAllTextAsync(Path.Join(root, temporary), contents);
            }

            var job = await JobAsync(id, blocked: true);
            job.JobData[DownloadProcessingJob.PendingSwapKey] = JsonSerializer.Serialize(new
            {
                Book = _book.Id,
                Root = root,
                Old = new[]
                {
                    new
                    {
                        Path = Path.Join(root, "Book.mp3"),
                        Temporary = temporary,
                        Length = contents.Length,
                        Digest = Convert.ToHexString(SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(contents)))
                    }
                },
                Incoming = Array.Empty<object>()
            });
            job.MarkAsFailed("interrupted");
            job.CompletedAt = DateTime.UtcNow.AddDays(-30);
            await _downloadProcessingJobRepository.UpdateAsync(job);
            return job.Id;
        }

        private string[] Download(int kbps)
        {
            var folder = FileService.GetTempDirectory($"real-audio-{kbps}-{Guid.NewGuid():N}");
            return [.. Enumerable.Range(1, 2).Select(part =>
            {
                var target = Path.Join(folder, $"Upgrade Test - Part {part}.mp3");
                File.Copy(Path.Join(AppContext.BaseDirectory, "Data", "Audio", $"upgrade-{kbps}-part{part}.mp3"), target);
                return target;
            })];
        }

        private async Task<DownloadProcessingJob> JobAsync(string id, bool complete = false, bool blocked = false)
        {
            // A book can have only one active download, so the one before this has to be finished.
            foreach (var earlier in (await _downloadRepository.GetByAudiobookIdAsync(_book.Id))
                .Where(earlier => earlier.Status == DownloadStatus.ImportPending))
            {
                earlier.SetStatus(DownloadStatus.Moved);
                await _downloadRepository.UpdateAsync(earlier);
            }

            var download = await _downloadRepository.AddAsync(new DownloadBuilder().WithId(id)
                .WithAudiobookId(_book.Id).WithStatus(DownloadStatus.ImportPending).Build());
            download.ActiveAudiobookDeduplicationKey = null;
            if (complete)
            {
                download.SetStatus(DownloadStatus.Moved);
            }
            else if (blocked)
            {
                download.SetStatus(DownloadStatus.ImportBlocked);
            }
            await _downloadRepository.UpdateAsync(download);
            return await _downloadProcessingJobRepository.AddAsync(new DownloadProcessingJobBuilder()
                .WithDownload(download).WithProcessing(DateTime.UtcNow).Build());
        }

        private Task<List<ImportResult>> ImportAsync(
            string[] files,
            DownloadProcessingJob? job = null,
            int firstImportFiles = 0) =>
            _provider.GetRequiredService<IDownloadImportService>().ImportDownloadFilesAsync(
                _book,
                [.. files],
                options: new DownloadImportOptions(ProcessingJob: job, FirstImportFileCount: firstImportFiles));

        private async Task RecycleAsync(string bin)
        {
            var settings = new Mock<IUpgradeSettingsStore>();
            settings.Setup(store => store.GetAsync(It.IsAny<CancellationToken>()))
                .ReturnsAsync(new UpgradeSettings { RecycleBinPaths = [bin] });
            // The temporary folder is this test's library root, and it holds the bin as well.
            await using (var db = await _provider.GetRequiredService<IDbContextFactory<ListenArrDbContext>>().CreateDbContextAsync())
            {
                await db.RootFolders.ExecuteDeleteAsync();
            }
            await new ReplacedReleaseRecycler(
                _provider.GetRequiredService<IDbContextFactory<ListenArrDbContext>>(),
                settings.Object,
                _provider.GetRequiredService<IAudiobookOperationCoordinator>(),
                _provider.GetRequiredService<IFilesystemMutationCoordinator>(),
                Mock.Of<ILibraryFilesystemReadiness>(r => r.WaitUntilReadyAsync(It.IsAny<CancellationToken>()) == Task.CompletedTask),
                NullLogger<ReplacedReleaseRecycler>.Instance).RunCycleAsync();
            await AddAuthorizedRootAsync(FileService.GetTempPath());
        }

        private string[] AudioPaths() => [.. Directory.GetFiles(_library, "*.mp3").Order(StringComparer.Ordinal)];

        private string[] AudioNames() => [.. AudioPaths().Select(path => Path.GetFileName(path))];

        private static string Digest(string path) => Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(path)));

        private static AudioMetadata Probe(string path)
        {
            using var process = Process.Start(new ProcessStartInfo("ffprobe")
            {
                ArgumentList = { "-v", "error", "-print_format", "json", "-show_format", "-show_streams", path },
                RedirectStandardOutput = true
            })!;
            using var document = JsonDocument.Parse(process.StandardOutput.ReadToEnd());
            process.WaitForExit();
            return FfprobeMetadataMapper.Map(document.RootElement, path);
        }
    }
}
