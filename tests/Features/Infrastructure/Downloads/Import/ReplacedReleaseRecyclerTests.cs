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
using Listenarr.Infrastructure.Downloads.Import;
using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;
using Microsoft.EntityFrameworkCore;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.Downloads.Import
{
    [Trait("Name", nameof(ReplacedReleaseRecyclerTests))]
    [Trait("Category", "Downloads")]
    public sealed class ReplacedReleaseRecyclerTests : BaseTests
    {
        [Fact]
        public async Task RunCycle_MovesTheOldCopyAndRecordsWhereItWent()
        {
            var (book, bin) = Folders();
            var backup = await AddUpgradeAsync(book, "Part 1.mp3", "old audio");
            var newCopy = Path.Join(book, "Book.m4b");
            await File.WriteAllTextAsync(newCopy, "new audio");

            await RunAsync(bin);

            Assert.False(File.Exists(backup));
            Assert.Equal("new audio", await File.ReadAllTextAsync(newCopy));
            var stored = Assert.Single(Directory.GetFiles(bin, "Part 1.mp3", SearchOption.AllDirectories));
            Assert.Equal("old audio", await File.ReadAllTextAsync(stored));
            Assert.Contains("moved to", (await HistoryAsync()).Message, StringComparison.Ordinal);

            await RunAsync(bin);
            Assert.Single(Directory.GetDirectories(Path.Join(bin, ReplacedReleaseRecycler.BinFolderName)));
        }

        [Fact]
        public async Task RunCycle_WithoutABinLeavesTheBackupInPlace()
        {
            var (book, _) = Folders();
            var backup = await AddUpgradeAsync(book, "Book.mp3", "old audio");

            await RunAsync();

            Assert.True(File.Exists(backup));
        }

        [Fact]
        public async Task RunCycle_KeepsTheBackupWhenTheBinCannotBeReached()
        {
            var (book, bin) = Folders();
            var backup = await AddUpgradeAsync(book, "Book.mp3", "old audio");

            await RunAsync(Path.Join(bin, "unplugged"));
            Assert.True(File.Exists(backup));

            await RunAsync(bin);
            Assert.False(File.Exists(backup));
        }

        [Fact]
        public async Task RunCycle_RefusesAHistoryEntryThatPointsOutsideTheBook()
        {
            var (book, bin) = Folders();
            var other = Path.Join(FileService.GetTempDirectory("other-book"), "Keep.mp3");
            await File.WriteAllTextAsync(other, "someone else's audio");
            await AddHistoryAsync(book, other, "Keep.mp3");

            await RunAsync(bin);

            Assert.True(File.Exists(other));
            Assert.Empty(Directory.GetFiles(bin, "*.mp3", SearchOption.AllDirectories));
        }

        [Fact]
        public async Task Cleanup_DeletesOnlyExpiredCopiesThatListenarrStored()
        {
            var (_, bin) = Folders();
            var expired = await AddStoredAsync(bin, "expired", DateTime.UtcNow.AddDays(-40));
            var recent = await AddStoredAsync(bin, "recent", DateTime.UtcNow.AddDays(-2));
            var unmarked = Directory.CreateDirectory(Path.Join(bin, ReplacedReleaseRecycler.BinFolderName, "mine")).FullName;
            var elsewhere = Directory.CreateDirectory(Path.Join(bin, "Deleted by another app")).FullName;

            await RunAsync(new UpgradeSettings { RecycleBinPaths = [bin], RecycleBinCleanupDays = 30 });

            Assert.False(Directory.Exists(expired));
            Assert.True(Directory.Exists(recent));
            Assert.True(Directory.Exists(unmarked));
            Assert.True(Directory.Exists(elsewhere));
        }

        [Fact]
        public async Task RunCycle_LeavesABinAloneOnceItOverlapsALibraryFolder()
        {
            var (book, bin) = Folders();
            var backup = await AddUpgradeAsync(book, "Book.mp3", "old audio");
            var expired = await AddStoredAsync(bin, "expired", DateTime.UtcNow.AddDays(-40));
            await _rootFolderRepository.AddAsync(new RootFolderBuilder().WithPath(bin).WithName("Added later").Build());

            await RunAsync(new UpgradeSettings { RecycleBinPaths = [bin], RecycleBinCleanupDays = 30 });

            Assert.True(File.Exists(backup));
            Assert.True(Directory.Exists(expired));
        }

        [Fact]
        public async Task RunCycle_FindsTheOldCopyAfterTheBookWasMoved()
        {
            var (before, bin) = Folders();
            var after = FileService.GetTempDirectory("moved-book");
            var backup = await AddUpgradeAsync(before, "Book.mp3", "old audio", id: 41);
            File.Move(backup, Path.Join(after, Path.GetFileName(backup)));
            await _audiobookRepository.AddAsync(new Audiobook { Id = 41, Title = "Moved", BasePath = after });

            await RunAsync(bin);

            Assert.Empty(Directory.GetFiles(after));
            Assert.Single(Directory.GetFiles(bin, "Book.mp3", SearchOption.AllDirectories));
        }

        [Fact]
        public async Task ClearingHistoryKeepsTheRecordOfACopyThatIsStillHidden()
        {
            var (book, bin) = Folders();
            await AddUpgradeAsync(book, "Book.mp3", "old audio");
            var entry = await HistoryAsync();

            Assert.False(await _historyRepository.DeleteAsync(entry.Id));
            await _historyRepository.DeleteAllAsync();
            await _historyRepository.DeleteOlderThanAsync(DateTime.UtcNow.AddDays(1));
            Assert.Equal(entry.Id, (await HistoryAsync()).Id);

            await RunAsync(bin);
            Assert.True(await _historyRepository.DeleteAsync(entry.Id));
        }

        [Fact]
        public async Task MoveBetweenDrives_KeepsTheOriginalUntilTheCopyMatches()
        {
            var folder = FileService.GetTempDirectory("between-drives");
            var backup = await FileService.GetFileAsync(folder, "copy.bak", "old audio");
            var target = Path.Join(folder, "stored.mp3");
            var digest = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData("old audio"u8));

            await Assert.ThrowsAsync<IOException>(() => ReplacedReleaseRecycler.MoveFileAsync(
                backup, target, 9, new string('0', 64), sameDrive: false, CancellationToken.None));
            Assert.True(File.Exists(backup));
            Assert.False(File.Exists(target));

            // What an interrupted copy leaves behind is not mistaken for the real thing.
            await File.WriteAllTextAsync(target, "old");
            await ReplacedReleaseRecycler.MoveFileAsync(backup, target, 9, digest, sameDrive: false, CancellationToken.None);
            Assert.False(File.Exists(backup));
            Assert.Equal("old audio", await File.ReadAllTextAsync(target));
        }

        [Fact]
        public async Task Cleanup_KeepsAnythingItDidNotPutThere()
        {
            var (_, bin) = Folders();
            var expired = await AddStoredAsync(bin, "expired", DateTime.UtcNow.AddDays(-40));
            var mine = Path.Join(expired, "my notes.txt");
            await File.WriteAllTextAsync(mine, "keep");

            await RunAsync(new UpgradeSettings { RecycleBinPaths = [bin], RecycleBinCleanupDays = 30 });

            Assert.True(File.Exists(mine));
            Assert.False(File.Exists(Path.Join(expired, ReplacedReleaseRecycler.MarkerFileName)));
        }

        private (string Book, string Bin) Folders() =>
            (FileService.GetTempDirectory("upgraded-book"), FileService.GetTempDirectory("recycle-bin"));

        private async Task<string> AddUpgradeAsync(string book, string name, string contents, int id = 7)
        {
            var temporary = $".listenarr-upgrade-{Guid.NewGuid():N}-0.bak";
            var backup = Path.Join(book, temporary);
            await File.WriteAllTextAsync(backup, contents);
            await AddHistoryAsync(book, Path.Join(book, name), temporary, id);
            return backup;
        }

        private async Task AddHistoryAsync(string root, string path, string temporary, int id = 7) =>
            await _historyRepository.AddAsync(new History
            {
                AudiobookId = id,
                AudiobookTitle = "Dune: Part One?",
                EventType = "ReleaseUpgraded",
                Timestamp = DateTime.UtcNow,
                Message = "Previous release retained as recoverable backups.",
                Data = JsonSerializer.Serialize(new
                {
                    Book = id,
                    Root = root,
                    Old = new[] { new { Path = path, Temporary = temporary, Length = 9, Digest = "x", Identity = (string?)null } },
                    Incoming = Array.Empty<object>()
                })
            });

        private static async Task<string> AddStoredAsync(string bin, string name, DateTime when)
        {
            var folder = Directory.CreateDirectory(Path.Join(bin, ReplacedReleaseRecycler.BinFolderName, name)).FullName;
            await File.WriteAllTextAsync(
                Path.Join(folder, ReplacedReleaseRecycler.MarkerFileName),
                JsonSerializer.Serialize(new { AudiobookId = 1, Title = name, RecycledAtUtc = when, Files = Array.Empty<object>() }));
            return folder;
        }

        private async Task<History> HistoryAsync()
        {
            await using var db = await _provider.GetRequiredService<IDbContextFactory<ListenArrDbContext>>().CreateDbContextAsync();
            return await db.History.AsNoTracking().SingleAsync(entry => entry.EventType == "ReleaseUpgraded");
        }

        private Task RunAsync(params string[] bins) => RunAsync(new UpgradeSettings { RecycleBinPaths = bins });

        private async Task RunAsync(UpgradeSettings settings)
        {
            var store = new Mock<IUpgradeSettingsStore>();
            store.Setup(s => s.GetAsync(It.IsAny<CancellationToken>())).ReturnsAsync(settings);
            var recycler = new ReplacedReleaseRecycler(
                _provider.GetRequiredService<IDbContextFactory<ListenArrDbContext>>(),
                store.Object,
                _provider.GetRequiredService<IAudiobookOperationCoordinator>(),
                _provider.GetRequiredService<IFilesystemMutationCoordinator>(),
                Mock.Of<ILibraryFilesystemReadiness>(r => r.WaitUntilReadyAsync(It.IsAny<CancellationToken>()) == Task.CompletedTask),
                NullLogger<ReplacedReleaseRecycler>.Instance);
            await recycler.RunCycleAsync();
        }
    }
}
