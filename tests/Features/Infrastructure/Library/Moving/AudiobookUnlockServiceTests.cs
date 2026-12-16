using System.Security.Cryptography;
using System.Text;
using Listenarr.Tests.Common;
using Microsoft.EntityFrameworkCore;

namespace Listenarr.Tests.Features.Infrastructure.Library.Moving;

[Trait("Name", "AudiobookUnlockServiceTests")]
[Trait("Category", "Infrastructure")]
public sealed class AudiobookUnlockServiceTests : BaseTests
{
    [Fact]
    public async Task UnlockAsync_MoveStoppedHalfWay_PutsTheBookBackTogether()
    {
        var (bookId, source, target) = await CreateStuckMoveAsync(bookAtTarget: false);
        // The first file was already carried off; the second was only copied.
        await WriteAsync(Path.Join(target, "1.m4b"), "part one");
        await WriteAsync(Path.Join(source, "2.m4b"), "part two");
        await WriteAsync(Path.Join(target, "2.m4b"), "part two");
        var service = _provider.GetRequiredService<IAudiobookUnlockService>();

        var before = await service.GetStateAsync(bookId);
        var result = await service.UnlockAsync(bookId);

        Assert.True(before.Locked);
        Assert.True(before.CanUnlock);
        Assert.True(result.Unlocked, result.Message);
        Assert.Equal("part one", await File.ReadAllTextAsync(Path.Join(source, "1.m4b")));
        Assert.Equal("part two", await File.ReadAllTextAsync(Path.Join(source, "2.m4b")));
        Assert.False(File.Exists(Path.Join(target, "1.m4b")));
        Assert.Equal([Path.Join(target, "2.m4b")], result.LeftFiles);
        Assert.False((await service.GetStateAsync(bookId)).Locked);
    }

    [Fact]
    public async Task UnlockAsync_BookAlreadyAtItsNewPlace_LeavesEveryFileAlone()
    {
        var (bookId, source, target) = await CreateStuckMoveAsync(bookAtTarget: true);
        await WriteAsync(Path.Join(target, "1.m4b"), "part one");
        await WriteAsync(Path.Join(target, "2.m4b"), "part two");
        await WriteAsync(Path.Join(source, "2.m4b"), "part two");

        var result = await _provider.GetRequiredService<IAudiobookUnlockService>().UnlockAsync(bookId);

        Assert.True(result.Unlocked, result.Message);
        Assert.Equal("part one", await File.ReadAllTextAsync(Path.Join(target, "1.m4b")));
        Assert.Equal("part two", await File.ReadAllTextAsync(Path.Join(target, "2.m4b")));
        Assert.Equal([Path.Join(source, "2.m4b")], result.LeftFiles);
    }

    [Fact]
    public async Task UnlockAsync_FileWithOtherContentAtTheNewPlace_IsNotTakenForTheBooks()
    {
        var (bookId, source, target) = await CreateStuckMoveAsync(bookAtTarget: false);
        await WriteAsync(Path.Join(target, "1.m4b"), "not it!!");
        await WriteAsync(Path.Join(source, "2.m4b"), "part two");

        var result = await _provider.GetRequiredService<IAudiobookUnlockService>().UnlockAsync(bookId);

        Assert.True(result.Unlocked, result.Message);
        Assert.Equal("not it!!", await File.ReadAllTextAsync(Path.Join(target, "1.m4b")));
        Assert.Equal([Path.Join(target, "1.m4b")], result.FilesToCheck);
        Assert.False(File.Exists(Path.Join(source, "1.m4b")));
        Assert.Contains("rescan", result.Message, StringComparison.Ordinal);
    }

    [Fact]
    public async Task UnlockAsync_ListedFileIsDamaged_DoesNotCallTheGoodCopyExtra()
    {
        var (bookId, source, target) = await CreateStuckMoveAsync(bookAtTarget: true);
        await WriteAsync(Path.Join(target, "1.m4b"), "part ###");
        await WriteAsync(Path.Join(source, "1.m4b"), "part one");
        await WriteAsync(Path.Join(target, "2.m4b"), "part two");
        await WriteAsync(Path.Join(source, "2.m4b"), "part");

        var result = await _provider.GetRequiredService<IAudiobookUnlockService>().UnlockAsync(bookId);

        Assert.True(result.Unlocked, result.Message);
        Assert.Empty(result.LeftFiles);
        Assert.Equal([Path.Join(target, "1.m4b"), Path.Join(source, "1.m4b")], result.FilesToCheck);
        Assert.Contains("may be damaged", result.Message, StringComparison.Ordinal);
        Assert.Equal("part one", await File.ReadAllTextAsync(Path.Join(source, "1.m4b")));
        // The unfinished copy of the second file held nothing of its own.
        Assert.False(File.Exists(Path.Join(source, "2.m4b")));
    }

    [Fact]
    public async Task UnlockAsync_LeftoverCopyCannotBeRead_StillUnlocks()
    {
        var (bookId, source, target) = await CreateStuckMoveAsync(bookAtTarget: false);
        await WriteAsync(Path.Join(source, "1.m4b"), "part one");
        await WriteAsync(Path.Join(source, "2.m4b"), "cut");
        var copy = Path.Join(target, "1.m4b");
        await WriteAsync(copy, "part one");
        await using var held = new FileStream(copy, FileMode.Open, FileAccess.ReadWrite, FileShare.None);

        var result = await _provider.GetRequiredService<IAudiobookUnlockService>().UnlockAsync(bookId);

        Assert.True(result.Unlocked, result.Message);
        Assert.Empty(result.LeftFiles);
        Assert.Equal([Path.Join(source, "2.m4b"), copy], result.FilesToCheck);
        Assert.Contains("may be damaged", result.Message, StringComparison.Ordinal);
    }

    [Fact]
    public async Task UnlockAsync_ImportThatNeedsRepair_ReleasesTheBook()
    {
        var folder = FileService.GetTempDirectory("unlock-import-" + Guid.NewGuid().ToString("N"));
        var file = Path.Join(folder, "Book.m4b");
        await WriteAsync(file, "imported, then given new tags");
        var book = await _audiobookRepository.AddAsync(new Audiobook { Title = "Imported", BasePath = folder });
        await _audiobookFileRepository.AddAsync(new AudiobookFile
        {
            AudiobookId = book.Id,
            Path = file,
            Format = "m4b"
        });
        await using (var db = await _provider.GetRequiredService<IDbContextFactory<ListenArrDbContext>>()
            .CreateDbContextAsync())
        {
            db.FileMutationJournals.Add(new FileMutationJournal
            {
                OperationId = Guid.NewGuid(),
                Action = FileAction.Copy,
                SourcePath = Path.Join(folder, "download", "Book.m4b"),
                DestinationPath = file,
                SourceLength = 8,
                SourceSha256 = new string('A', 64),
                State = FileMutationJournalState.NeedsAttention,
                AudiobookId = book.Id
            });
            await db.SaveChangesAsync();
        }

        var service = _provider.GetRequiredService<IAudiobookUnlockService>();
        Assert.True((await service.GetStateAsync(book.Id)).Locked);

        var result = await service.UnlockAsync(book.Id);

        Assert.True(result.Unlocked, result.Message);
        Assert.Empty(result.FilesToCheck);
        Assert.Equal("imported, then given new tags", await File.ReadAllTextAsync(file));
    }

    [Fact]
    public async Task UnlockAsync_OtherDriveIsGoneButTheBookIsWhole_Unlocks()
    {
        var (bookId, source, target) = await CreateStuckMoveAsync(bookAtTarget: false);
        await WriteAsync(Path.Join(source, "1.m4b"), "part one");
        await WriteAsync(Path.Join(source, "2.m4b"), "part two");
        Directory.Delete(target, recursive: true);
        await AddRootRowAsync(target);

        var result = await _provider.GetRequiredService<IAudiobookUnlockService>().UnlockAsync(bookId);

        Assert.True(result.Unlocked, result.Message);
        Assert.Contains(target, result.Message, StringComparison.Ordinal);
    }

    [Fact]
    public async Task UnlockAsync_LibraryFolderIsAway_KeepsTheBookLocked()
    {
        var (bookId, _, target) = await CreateStuckMoveAsync(bookAtTarget: false);
        Directory.Delete(target, recursive: true);
        await AddRootRowAsync(target);

        var result = await _provider.GetRequiredService<IAudiobookUnlockService>().UnlockAsync(bookId);

        Assert.False(result.Unlocked);
        Assert.Contains(target, result.Message, StringComparison.Ordinal);
    }

    [Fact]
    public async Task UnlockAsync_FreeBook_SaysSo()
    {
        var book = await _audiobookRepository.AddAsync(new Audiobook { Title = "Free" });

        var result = await _provider.GetRequiredService<IAudiobookUnlockService>().UnlockAsync(book.Id);

        Assert.True(result.Unlocked);
        Assert.Empty(result.LeftFiles);
    }

    private async Task<(int BookId, string Source, string Target)> CreateStuckMoveAsync(bool bookAtTarget)
    {
        var source = FileService.GetTempDirectory("unlock-source-" + Guid.NewGuid().ToString("N"));
        var target = FileService.GetTempDirectory("unlock-target-" + Guid.NewGuid().ToString("N"));
        var home = bookAtTarget ? target : source;
        var book = await _audiobookRepository.AddAsync(new Audiobook { Title = "Stuck", BasePath = home });
        foreach (var name in new[] { "1.m4b", "2.m4b" })
        {
            await _audiobookFileRepository.AddAsync(new AudiobookFile
            {
                AudiobookId = book.Id,
                Path = Path.Join(home, name),
                Format = "m4b"
            });
        }

        await using var db = await _provider.GetRequiredService<IDbContextFactory<ListenArrDbContext>>()
            .CreateDbContextAsync();
        db.MoveJobs.Add(new MoveJob
        {
            AudiobookId = book.Id,
            SourcePath = source,
            RequestedPath = target,
            ExecutionProtocolVersion = MoveExecutionProtocol.Current,
            Status = MoveJobStatus.NeedsAttention,
            Phase = MoveJobPhase.Copying,
            Entries = [Entry("1.m4b", "part one"), Entry("2.m4b", "part two")]
        });
        await db.SaveChangesAsync();
        return (book.Id, source, target);
    }

    private async Task AddRootRowAsync(string path)
    {
        await using var db = await _provider.GetRequiredService<IDbContextFactory<ListenArrDbContext>>()
            .CreateDbContextAsync();
        db.RootFolders.Add(new RootFolder { Name = "Away", Path = path });
        await db.SaveChangesAsync();
    }

    private static MoveJobEntry Entry(string name, string content) => new()
    {
        RelativePath = name,
        EntryType = MoveJobEntryType.File,
        Length = content.Length,
        LastWriteTimeUtc = DateTime.UtcNow,
        Sha256 = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(content))),
        CopyState = MoveJobEntryCopyState.Verified
    };

    private static Task WriteAsync(string path, string content) => File.WriteAllTextAsync(path, content);
}
