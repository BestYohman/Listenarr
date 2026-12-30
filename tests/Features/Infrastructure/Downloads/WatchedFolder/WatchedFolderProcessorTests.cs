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

using Listenarr.Infrastructure.Downloads.WatchedFolder;
using Listenarr.Tests.Builders;
using Listenarr.Tests.Common;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.Downloads.WatchedFolder;

[Trait("Name", nameof(WatchedFolderProcessorTests))]
[Trait("Category", "WatchedFolder")]
public sealed class WatchedFolderProcessorTests : BaseTests
{
    private readonly ManualClock _clock = new();
    private readonly Mock<IMetadataService> _metadata = new();
    private string _folder = string.Empty;

    [Theory]
    [InlineData("Megan Miranda (2024) Daughter of Mine", "Megan Miranda - Daughter of Mine (2024)")]
    [InlineData("Megan_Miranda_-_Daughter_of_Mine", "Megan Miranda - Daughter of Mine")]
    [InlineData("Daughter of Mine (2024)", "Daughter of Mine (2024)")]
    [InlineData("Megan Miranda - Daughter of Mine (2024) MP3", "Megan Miranda - Daughter of Mine (2024) MP3")]
    public void AsReleaseTitle_PutsTheAuthorFirst(string name, string expected) =>
        Assert.Equal(expected, WatchedBookFolder.AsReleaseTitle(name));

    [Fact]
    public void Find_TakesWholeBooksOnly()
    {
        var root = FileService.GetTempDirectory("found");
        AddFile(root, "loose.mp3");
        AddFile(root, "Author - Two Discs", "CD1", "01.mp3");
        AddFile(root, "Author - Two Discs", "CD 2", "01.mp3");
        AddFile(root, "_UNPACK_Author - Busy", "01.mp3");
        AddFile(root, "Movie", "film.mkv");
        AddFile(root, "6615e45d", "Author - Inside", "book.m4b");

        var found = WatchedBookFolder.Find(root);

        Assert.Equal(["Inside", "Two Discs"], found.Select(folder => folder.Names[0].Split(" - ")[1]).Order());
        Assert.Equal(2, found.Single(folder => folder.Path.EndsWith("Two Discs", StringComparison.Ordinal)).AudioFiles.Count);
    }

    [Fact]
    public void Find_TakesLooseFilesOnlyWhenAsked()
    {
        var root = FileService.GetTempDirectory("loose");
        AddFile(root, "Megan Miranda - Daughter of Mine.m4b");
        AddFile(root, "Megan Miranda", "The Last House Guest", "01.mp3");

        Assert.Single(WatchedBookFolder.Find(root));
        var found = WatchedBookFolder.Find(root, looseFiles: true);

        Assert.Equal(2, found.Count);
        Assert.Contains(found, book => book.Names[0] == "Megan Miranda - Daughter of Mine");
        Assert.Contains(found, book => book.Names.Contains("Megan Miranda - The Last House Guest"));
    }

    [Fact]
    public async Task RunCycleAsync_SendsAFinishedBookForImportOnce()
    {
        var book = await AddBookAsync("Daughter of Mine", "Megan Miranda");
        var processor = await StartAsync();
        var inner = "Megan Miranda (2024) Daughter of Mine";
        AddFile(_folder, "6615e45d1fe4a92ffd2b00d0", "release.nfo");
        AddFile(_folder, "6615e45d1fe4a92ffd2b00d0", inner, $"{inner}.mp3");

        await processor.RunCycleAsync(CancellationToken.None);
        Assert.Empty(await _downloadRepository.GetAllAsync());
        Assert.Contains("Waiting", Assert.Single(processor.Report.Items).Message);

        _clock.Pass(WatchedFolderProcessor.Settled);
        await processor.RunCycleAsync(CancellationToken.None);
        _clock.Pass(WatchedFolderProcessor.TryAgain);
        await processor.RunCycleAsync(CancellationToken.None);

        var download = Assert.Single(await _downloadRepository.GetAllAsync());
        Assert.Equal(book.Id, download.AudiobookId);
        Assert.Equal(DownloadStatus.Completed, download.Status);
        Assert.Equal(Path.Join(_folder, "6615e45d1fe4a92ffd2b00d0", inner), download.DownloadPath);
        Assert.Single(await _downloadProcessingJobRepository.GetByDownloadIdAsync(download.Id));
        Assert.Contains("Sent for import", Assert.Single(processor.Report.Items).Message);
    }

    [Fact]
    public async Task RunCycleAsync_WaitsWhileFilesStillChange()
    {
        await AddBookAsync("Daughter of Mine", "Megan Miranda");
        var processor = await StartAsync();
        AddFile(_folder, "Megan Miranda - Daughter of Mine", "01.mp3");
        await processor.RunCycleAsync(CancellationToken.None);

        _clock.Pass(WatchedFolderProcessor.Settled);
        AddFile(_folder, "Megan Miranda - Daughter of Mine", "02.mp3");
        await processor.RunCycleAsync(CancellationToken.None);

        Assert.Empty(await _downloadRepository.GetAllAsync());
        Assert.Contains("Waiting", Assert.Single(processor.Report.Items).Message);
    }

    [Theory]
    [InlineData("Someone Else - Daughter of Mine")]
    [InlineData("Megan Miranda - The Last House Guest")]
    public async Task RunCycleAsync_LeavesWhatDoesNotMatch(string name)
    {
        await AddBookAsync("Daughter of Mine", "Megan Miranda");
        var processor = await StartAsync();
        AddFile(_folder, name, "01.mp3");

        await RunUntilSettledAsync(processor);

        Assert.Empty(await _downloadRepository.GetAllAsync());
        Assert.Contains("Does not match", Assert.Single(processor.Report.Items).Message);
    }

    [Theory]
    [InlineData("Allison Brennan - [Lucy Kincaid 10] - No Good Deed (u457~39-64.44-js-chap)", true)]
    [InlineData("Allison Brennan ~ [Lucy Kincaid 10] - No Good Deed (2015)", true)]
    [InlineData("Allison Brennan - LK10 No Good Deed", true)]
    [InlineData("Allison Brennan - [Lucy Kincaid 11] - No Good Deed", false)]
    [InlineData("Allison Brennan - No Good Deed (Abridged)", false)]
    [InlineData("Allison Brennan - No Good Deed Either", false)]
    [InlineData("Another Author - No Good Deed", false)]
    [InlineData("No Good Deed", false)]
    [InlineData("No Good Deed - Allison Brennan", true)]
    [InlineData("No Good Deed by Allison Brennan (Unabridged)", true)]
    [InlineData("Allison J. Brennan & Someone Else - No Good Deed [MP3]", true)]
    [InlineData("A. Brennan - No Good Deed", false)]
    [InlineData("Allison Brennan - Lucy Kincaid - 10 - No Good Deed", true)]
    public void IsExactly_WantsTheAuthorAndTheWholeTitle(string name, bool expected)
    {
        var book = new AudiobookBuilder().WithTitle("No Good Deed").WithAuthor("Allison Brennan").WithSeriesNumber("10").Build();

        Assert.Equal(expected, WatchedFolderName.IsExactly(name, book));
    }

    [Theory]
    [InlineData("The Preditorial Page: Avery Shaw Mystery Book 5", true)]
    [InlineData("The Preditorial Page: The Sequel", false)]
    public void IsExactly_KnowsASeriesBehindTheTitle(string title, bool expected)
    {
        var book = new AudiobookBuilder().WithTitle(title).WithAuthor("Amanda M. Lee").Build();

        Assert.Equal(expected, WatchedFolderName.IsExactly("Amanda M Lee - Avery Shaw 05 - The Preditorial Page (2015)", book));
    }

    [Theory]
    [InlineData("Allison Brennan - No Good Deed - 001", "Allison Brennan - No Good Deed - 039", "Allison Brennan - No Good Deed")]
    [InlineData("Allison Brennan - LK06 Stolen Part01 of 02", "Allison Brennan - LK06 Stolen Part02 of 02", "Allison Brennan - LK06 Stolen")]
    [InlineData("Joseph Heller - Catch 22 - 01", "Joseph Heller - Catch 22 - 02", "Joseph Heller - Catch 22")]
    [InlineData("Chapter 01", "Chapter 02", null)]
    public void SharedBy_LeavesOutTheTrackNumber(string first, string second, string? expected) =>
        Assert.Equal(expected, WatchedFolderName.SharedBy([$"{first}.mp3", $"{second}.mp3"]));

    [Fact]
    public async Task RunCycleAsync_ReadsTheNameThatTheFilesShare()
    {
        var book = await AddBookAsync("Stolen", "Allison Brennan");
        var processor = await StartAsync();
        AddFile(_folder, "57d5705a202b4d6fa0e68727", "Allison Brennan - LK06 Stolen Part01 of 02.mp3");
        AddFile(_folder, "57d5705a202b4d6fa0e68727", "Allison Brennan - LK06 Stolen Part02 of 02.mp3");

        await RunUntilSettledAsync(processor);

        Assert.Equal(book.Id, Assert.Single(await _downloadRepository.GetAllAsync()).AudiobookId);
    }

    [Fact]
    public async Task RunCycleAsync_LeavesABookThatHasFiles()
    {
        var book = await AddBookAsync("Daughter of Mine", "Megan Miranda");
        await _audiobookFileRepository.AddAsync(new AudiobookFile
        {
            AudiobookId = book.Id,
            Path = Path.Join(FileService.GetTempPath(), "have.m4b")
        });
        var processor = await StartAsync();
        AddFile(_folder, "Megan Miranda - Daughter of Mine", "01.mp3");

        await RunUntilSettledAsync(processor);

        Assert.Empty(await _downloadRepository.GetAllAsync());
    }

    [Fact]
    public async Task RunCycleAsync_LeavesABookThatIsAlreadyDownloading()
    {
        var book = await AddBookAsync("Daughter of Mine", "Megan Miranda");
        await _downloadRepository.AddAsync(new Download
        {
            AudiobookId = book.Id,
            Title = "Another copy",
            Status = DownloadStatus.Downloading,
            DownloadClientId = "qbittorrent"
        });
        var processor = await StartAsync();
        AddFile(_folder, "Megan Miranda - Daughter of Mine", "01.mp3");

        await RunUntilSettledAsync(processor);

        Assert.Single(await _downloadRepository.GetAllAsync());
        Assert.Contains("already has a download", Assert.Single(processor.Report.Items).Message);
    }

    [Fact]
    public async Task RunCycleAsync_AsksTheTagsWhenTheNamesSayNothing()
    {
        var book = await AddBookAsync("Daughter of Mine", "Megan Miranda");
        _metadata.Setup(service => service.ExtractFileMetadataAsync(It.IsAny<string>()))
            .ReturnsAsync(new AudioMetadata { AlbumArtist = "Megan Miranda", Album = "Daughter of Mine" });
        var processor = await StartAsync();
        AddFile(_folder, "6615e45d1fe4a92ffd2b00d0", "track.mp3");

        await RunUntilSettledAsync(processor);

        Assert.Equal(book.Id, Assert.Single(await _downloadRepository.GetAllAsync()).AudiobookId);
    }

    [Fact]
    public async Task RunCycleAsync_DeletesAnImportedDownloadAndTheFolderAroundIt()
    {
        var processor = await StartImportedAsync();
        AddFile(_folder, "6615e45d", "release.sfv");
        AddFile(_folder, "6615e45d", "Book", "cover.jpg");
        AddFile(_folder, "Another - Download", "01.mp3");

        await processor.RunCycleAsync(CancellationToken.None);

        Assert.False(Directory.Exists(Path.Join(_folder, "6615e45d")));
        Assert.True(File.Exists(Path.Join(_folder, "Another - Download", "01.mp3")));
        Assert.True(File.Exists(LibraryFile));
        Assert.Contains(processor.Report.Items, item => item.Message.Contains("was deleted", StringComparison.Ordinal));
    }

    [Fact]
    public async Task RunCycleAsync_KeepsTheFolderAroundWhenAnotherBookIsInIt()
    {
        var processor = await StartImportedAsync();
        AddFile(_folder, "6615e45d", "Another Book", "01.mp3");

        await processor.RunCycleAsync(CancellationToken.None);

        Assert.False(Directory.Exists(Path.Join(_folder, "6615e45d", "Book")));
        Assert.True(File.Exists(Path.Join(_folder, "6615e45d", "Another Book", "01.mp3")));
    }

    [Theory]
    [InlineData("02.mp3")]
    [InlineData("companion.epub")]
    public async Task RunCycleAsync_KeepsADownloadWithFilesTheLibraryDoesNotHave(string extra)
    {
        var processor = await StartImportedAsync();
        AddFile(_folder, "6615e45d", "Book", extra);

        await processor.RunCycleAsync(CancellationToken.None);

        Assert.True(File.Exists(Path.Join(_folder, "6615e45d", "Book", "01.mp3")));
        Assert.Contains("was kept", Assert.Single(processor.Report.Items).Message);
    }

    [Fact]
    public async Task RunCycleAsync_KeepsADownloadWhenTheLibraryCopyIsGoneOrDiffers()
    {
        var processor = await StartImportedAsync();
        File.WriteAllText(LibraryFile, "cut");
        await processor.RunCycleAsync(CancellationToken.None);
        File.Delete(LibraryFile);
        await processor.RunCycleAsync(CancellationToken.None);

        Assert.True(File.Exists(Path.Join(_folder, "6615e45d", "Book", "01.mp3")));
    }

    [Fact]
    public async Task RunCycleAsync_KeepsImportedDownloadsUnlessAsked()
    {
        var processor = await StartImportedAsync(delete: false);

        await processor.RunCycleAsync(CancellationToken.None);

        Assert.True(File.Exists(Path.Join(_folder, "6615e45d", "Book", "01.mp3")));
        Assert.Equal("Imported.", Assert.Single(processor.Report.Items).Message);
    }

    [Fact]
    public async Task RunCycleAsync_KeepsADownloadThatIsNotImportedYet()
    {
        var processor = await StartImportedAsync(status: DownloadStatus.ImportBlocked);

        await processor.RunCycleAsync(CancellationToken.None);

        Assert.True(File.Exists(Path.Join(_folder, "6615e45d", "Book", "01.mp3")));
    }

    [Fact]
    public async Task RunCycleAsync_DoesNothingWithoutAFolder()
    {
        var processor = await StartAsync(watch: false);
        AddFile(_folder, "Megan Miranda - Daughter of Mine", "01.mp3");

        await RunUntilSettledAsync(processor);

        Assert.Null(processor.Report.CheckedAt);
        Assert.Empty(processor.Report.Items);
    }

    [Fact]
    public async Task RunCycleAsync_SaysWhenTheFolderCannotBeOpened()
    {
        var processor = await StartAsync();
        Directory.Delete(_folder, recursive: true);

        await processor.RunCycleAsync(CancellationToken.None);

        Assert.NotNull(processor.Report.Problem);
    }

    private async Task RunUntilSettledAsync(WatchedFolderProcessor processor)
    {
        await processor.RunCycleAsync(CancellationToken.None);
        _clock.Pass(WatchedFolderProcessor.Settled);
        await processor.RunCycleAsync(CancellationToken.None);
    }

    private async Task<Audiobook> AddBookAsync(string title, string author)
    {
        Init(services => services.WithSingleton<IMetadataService>(_metadata.Object));
        var profile = await _qualityProfileRepository.AddAsync(new QualityProfile { Name = "Any" });
        return await _audiobookRepository.AddAsync(new AudiobookBuilder()
            .WithTitle(title)
            .WithAuthor(author)
            .WithMonitored()
            .WithQualityProfile(profile)
            .Build());
    }

    private string LibraryFile => Path.Join(FileService.GetTempPath(), "library", "Daughter of Mine.mp3");

    private async Task<WatchedFolderProcessor> StartImportedAsync(
        bool delete = true,
        DownloadStatus status = DownloadStatus.Moved)
    {
        var book = await AddBookAsync("Daughter of Mine", "Megan Miranda");
        var processor = await StartAsync(delete: delete);
        AddFile(LibraryFile);
        AddFile(_folder, "6615e45d", "Book", "01.mp3");
        await _audiobookFileRepository.AddAsync(new AudiobookFile
        {
            AudiobookId = book.Id,
            Path = LibraryFile
        });
        await _downloadRepository.AddAsync(new Download
        {
            AudiobookId = book.Id,
            Title = "Daughter of Mine",
            Status = status,
            DownloadClientId = "DDL",
            DownloadPath = Path.Join(_folder, "6615e45d", "Book"),
            Metadata = new Dictionary<string, object> { ["Source"] = "Watched folder" }
        });
        return processor;
    }

    private async Task<WatchedFolderProcessor> StartAsync(bool watch = true, bool delete = false)
    {
        _folder = FileService.GetTempDirectory("downloads");
        await _provider.GetRequiredService<IUpgradeSettingsStore>()
            .SaveAsync(new UpgradeSettings
            {
                WatchedFolder = watch ? _folder : string.Empty,
                DeleteImportedFromWatchedFolder = delete
            });
        return new WatchedFolderProcessor(
            _provider.GetRequiredService<IServiceScopeFactory>(),
            _clock,
            NullLogger<WatchedFolderProcessor>.Instance);
    }

    private static void AddFile(params string[] parts)
    {
        var path = Path.Join(parts);
        Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        File.WriteAllText(path, "audio");
    }

    private sealed class ManualClock : TimeProvider
    {
        private DateTimeOffset _now = new(2026, 12, 28, 12, 0, 0, TimeSpan.Zero);

        public void Pass(TimeSpan time) => _now += time;

        public override DateTimeOffset GetUtcNow() => _now;
    }
}
