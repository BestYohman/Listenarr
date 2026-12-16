using System.IO.Compression;
using Listenarr.Infrastructure.SystemDiagnostics.Updates;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Infrastructure.SystemDiagnostics.Updates;

[Trait("Name", nameof(UpdateFileSwapTests))]
[Trait("Category", "SystemDiagnostics")]
public sealed class UpdateFileSwapTests : BaseTests
{
    private const string Executable = "Listenarr.Api.exe";

    [Fact]
    public void Swap_PutsTheNewBuildInAndLeavesTheUsersFilesAlone()
    {
        var folders = CreateInstall();
        var files = UpdateFileSwap.Compare(folders, Executable);

        UpdateFileSwap.Swap(folders, files);

        Assert.Equal("new program", Read(folders.Install, Executable));
        Assert.Equal("new page", Read(folders.Install, "wwwroot", "index.html"));
        Assert.Equal("new script", Read(folders.Install, "wwwroot", "assets", "b.js"));
        Assert.Equal("settings", Read(folders.Install, "config", "config.json"));
        Assert.Equal("mine", Read(folders.Install, "start-listenarr.cmd"));
        Assert.Equal("recent script", Read(folders.Install, "wwwroot", "assets", "a.js"));
        Assert.False(File.Exists(Path.Join(folders.Install, "wwwroot", "assets", "ancient.js")));
        Assert.Equal(Executable, files[^1].Path);
        Assert.DoesNotContain(files, file => file.Path == "same.dll");
    }

    [Theory]
    [InlineData(0)]
    [InlineData(1)]
    [InlineData(2)]
    [InlineData(3)]
    [InlineData(4)]
    public void Restore_AfterAnySwapThatWasCutOff_PutsTheOldBuildBack(int exchanged)
    {
        var folders = CreateInstall();
        var before = Snapshot(folders);
        var files = UpdateFileSwap.Compare(folders, Executable);
        Assert.Equal(4, files.Count);
        UpdateFileSwap.Swap(folders, [.. files.Take(exchanged)]);

        UpdateFileSwap.Restore(folders, files);
        UpdateFileSwap.Restore(folders, files);

        Assert.Equal(before, Snapshot(folders));
    }

    [Fact]
    public void Restore_OldFileMovedAwayButNewOneNotYetIn_PutsItBack()
    {
        var folders = CreateInstall();
        var before = Snapshot(folders);
        var files = UpdateFileSwap.Compare(folders, Executable);
        Directory.CreateDirectory(folders.Previous);
        File.Move(Path.Join(folders.Install, Executable), Path.Join(folders.Previous, Executable));

        UpdateFileSwap.Restore(folders, files);

        Assert.Equal(before, Snapshot(folders));
    }

    [Fact]
    public void UndoInterrupted_OnlyTouchesAnExchangeThatWasCutOff()
    {
        var folders = CreateInstall();
        var before = Snapshot(folders);
        var files = UpdateFileSwap.Compare(folders, Executable);
        UpdateFileSwap.Swap(folders, files);
        var plan = folders.WritePlan(new UpdatePlan
        {
            FromBuild = 1,
            ToBuild = 2,
            State = UpdatePlan.Swapped,
            Files = files,
            Executable = Path.Join(folders.Install, Executable),
            ProcessId = int.MaxValue
        });

        UpdateFinisher.UndoInterrupted(folders);
        Assert.Equal("new program", Read(folders.Install, Executable));

        folders.WritePlan(plan with { State = UpdatePlan.Swapping });
        UpdateFinisher.UndoInterrupted(folders);
        Assert.Equal(before, Snapshot(folders));
        Assert.Equal(UpdatePlan.Undone, folders.ReadPlan()!.State);
    }

    [Fact]
    public async Task RestoreDatabase_PutsTheCopyBackWithoutTheNewBuildsJournal()
    {
        var folder = FileService.GetTempDirectory("update-database");
        var database = await FileService.GetFileAsync(folder, "listenarr.db", "changed by the new build");
        var journal = await FileService.GetFileAsync(folder, "listenarr.db-wal", "more changes");
        var backup = await FileService.GetFileAsync(folder, "listenarr.before-update.db", "as it was");

        UpdateFinisher.RestoreDatabase(new UpdatePlan
        {
            FromBuild = 1,
            ToBuild = 2,
            State = UpdatePlan.Swapped,
            Executable = Executable,
            DatabasePath = database,
            DatabaseBackup = backup
        });

        Assert.Equal("as it was", await File.ReadAllTextAsync(database));
        Assert.False(File.Exists(journal));
    }

    [Theory]
    [InlineData("config/config.json")]
    [InlineData("updates/plan.json")]
    [InlineData("../outside.txt")]
    public void Extract_PackageThatReachesOutsideTheProgram_IsRefused(string entry)
    {
        var folder = FileService.GetTempDirectory("update-package");
        var package = CreatePackage(folder, Executable, "wwwroot/index.html", entry);

        var refusal = Record.Exception(() =>
            UpdatePackage.Extract(package, Path.Join(folder, "new"), Executable, 2));

        Assert.True(refusal is InvalidDataException or IOException, $"{refusal}");
        Assert.False(File.Exists(Path.Join(folder, "outside.txt")));
    }

    [Fact]
    public void Extract_IncompletePackage_IsRefused()
    {
        var folder = FileService.GetTempDirectory("update-package");
        var package = CreatePackage(folder, "wwwroot/index.html");

        Assert.Throws<InvalidDataException>(() =>
            UpdatePackage.Extract(package, Path.Join(folder, "new"), Executable, 2));
    }

    [Theory]
    [InlineData("1.11.5-upgrades.24", 24)]
    [InlineData("1.11.5-upgrades.24+abc", 24)]
    [InlineData("1.11.5", null)]
    [InlineData("1.11.5-canary.3", null)]
    [InlineData(null, null)]
    public void ReadBuild_OnlyKnowsThisForksBuilds(string? version, int? expected) =>
        Assert.Equal(expected, UpdateEnvironment.ReadBuild(version));

    private static string CreatePackage(string folder, params string[] entries)
    {
        var package = Path.Join(folder, "package.zip");
        using var archive = ZipFile.Open(package, ZipArchiveMode.Create);
        foreach (var entry in entries)
        {
            using var writer = new StreamWriter(archive.CreateEntry(entry).Open());
            writer.Write("content");
        }

        return package;
    }

    private UpdateFolders CreateInstall()
    {
        var folders = new UpdateFolders(FileService.GetTempDirectory("update-install"));
        Write(folders.Install, "old program", Executable);
        Write(folders.Install, "same", "same.dll");
        Write(folders.Install, "old page", "wwwroot", "index.html");
        Write(folders.Install, "recent script", "wwwroot", "assets", "a.js");
        var ancient = Write(folders.Install, "ancient script", "wwwroot", "assets", "ancient.js");
        File.SetLastWriteTimeUtc(ancient, DateTime.UtcNow.AddDays(-90));
        Write(folders.Install, "settings", "config", "config.json");
        Write(folders.Install, "mine", "start-listenarr.cmd");
        Write(folders.New, "new program", Executable);
        Write(folders.New, "same", "same.dll");
        Write(folders.New, "new page", "wwwroot", "index.html");
        Write(folders.New, "new script", "wwwroot", "assets", "b.js");
        return folders;
    }

    private static string Write(string folder, string content, params string[] path)
    {
        var file = Path.Join([folder, .. path]);
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        File.WriteAllText(file, content);
        return file;
    }

    private static string Read(string folder, params string[] path) =>
        File.ReadAllText(Path.Join([folder, .. path]));

    private static string Snapshot(UpdateFolders folders) =>
        string.Join('\n', Directory.EnumerateFiles(folders.Install, "*", SearchOption.AllDirectories)
            .Where(file => !file.StartsWith(folders.Root, StringComparison.Ordinal))
            .Order(StringComparer.Ordinal)
            .Select(file => $"{file}: {File.ReadAllText(file)}"));
}
