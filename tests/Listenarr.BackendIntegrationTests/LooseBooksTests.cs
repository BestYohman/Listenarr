using System.Text.Json.Nodes;

using Xunit;

namespace Listenarr.BackendIntegrationTests;

/// <summary>
/// Books that lie loose in one folder, as a library that was never sorted has them: each can be added where
/// it is, and organizing one takes only its own files along, with its chapters in listening order.
/// </summary>
[Trait("Name", "LooseBooksTests")]
[Trait("Category", "BackendIntegration")]
public sealed class LooseBooksTests : BackendIntegrationTests
{
    private const string Author = "Loo Se";

    private string Shared => Path.Join(Host.LibraryPath, Author);

    [Fact]
    public async Task SeveralLooseBooks_AreAddedInPlace_AndOrganizedWithoutTheOthersFiles()
    {
        await UseNamingAsync();
        var firstAudio = WriteAudio("First Book.m4b");
        var secondAudio = WriteAudio("Second Book.m4b");
        File.WriteAllText(Path.Join(Shared, "Third Book.zip"), "a book still in its zip");
        File.WriteAllText(Path.Join(Shared, "cover.jpg"), "whose cover");

        var first = await AddInPlaceAsync("First Book", "B0LOOSE001", firstAudio);
        var second = await AddInPlaceAsync("Second Book", "B0LOOSE002", secondAudio);
        var result = await OrganizeAsync(first);

        Assert.True((bool)result["success"]!, result.ToJsonString());
        Assert.True(File.Exists(Path.Join(Shared, "First Book", "First Book.m4b")));
        Assert.True(File.Exists(secondAudio));
        Assert.Equal("a book still in its zip", File.ReadAllText(Path.Join(Shared, "Third Book.zip")));
        Assert.Equal("whose cover", File.ReadAllText(Path.Join(Shared, "cover.jpg")));
        var saved = await Host.GetJsonAsync($"/api/v1/library/{second}");
        Assert.Equal(secondAudio, (string?)saved["files"]![0]!["path"]);
    }

    [Fact]
    public async Task Organize_NumbersChaptersInListeningOrder()
    {
        await UseNamingAsync();
        var chapters = new[] { "1.m4b", "2.m4b", "10.m4b" }.Select(WriteAudio).ToArray();
        var id = await AddInPlaceAsync("Chapter Book", "B0LOOSE003", chapters);

        var preview = await Host.SendJsonAsync(HttpMethod.Post, $"/api/v1/library/{id}/rename/preview");

        var names = preview["fileRenames"]!.AsArray()
            .ToDictionary(file => (string)file!["currentFilename"]!, file => (string)file!["newFilename"]!);
        Assert.Equal("Chapter Book 1.m4b", names["1.m4b"]);
        Assert.Equal("Chapter Book 2.m4b", names["2.m4b"]);
        Assert.Equal("Chapter Book 3.m4b", names["10.m4b"]);
    }

    [Fact]
    public async Task MoveImport_OfAFileAnotherBookTracks_IsRefused()
    {
        await UseNamingAsync();
        var audio = WriteAudio("First Book.m4b");
        await AddInPlaceAsync("First Book", "B0LOOSE004", audio);
        var other = await AddAsync("Other Book", "B0LOOSE005", Path.Join(Host.LibraryPath, "Other"), filesStayInPlace: false);

        var import = await ImportAsync(other, "move", audio);

        var result = Assert.Single(import["results"]!.AsArray())!;
        Assert.False((bool)result["success"]!, result.ToJsonString());
        Assert.Contains("another book", (string?)result["error"], StringComparison.Ordinal);
        Assert.True(File.Exists(audio));
    }

    private string WriteAudio(string name)
    {
        Directory.CreateDirectory(Shared);
        var path = Path.Join(Shared, name);
        File.Copy(Path.Join(AppContext.BaseDirectory, "Data", "the-time-machine-silence.m4b"), path);
        return path;
    }

    private async Task UseNamingAsync()
    {
        var settings = (await Host.GetJsonAsync("/api/v1/configuration/settings")).AsObject();
        settings["folderNamingPattern"] = "{Author}/{Title}";
        settings["fileNamingPattern"] = "{Title}";
        settings["multiFileNamingPattern"] = "{Title} {ChapterNumber}";
        await Host.SendJsonAsync(HttpMethod.Post, "/api/v1/configuration/settings", settings);
    }

    private async Task<int> AddAsync(string title, string asin, string folder, bool filesStayInPlace)
    {
        // Added without authors, then given them, so the add stays offline (as the seed does).
        var added = await Host.SendJsonAsync(HttpMethod.Post, "/api/v1/library/add", new
        {
            metadata = new { title, authors = Array.Empty<string>(), asin, region = "us", source = "Audible" },
            monitored = false,
            autoSearch = false,
            destinationPath = folder,
            filesStayInPlace,
        });
        var id = (int)added["audiobook"]!["id"]!;
        await Host.SendOkAsync(HttpMethod.Put, $"/api/v1/library/{id}", new { authors = new[] { Author } });
        return id;
    }

    private async Task<int> AddInPlaceAsync(string title, string asin, params string[] audio)
    {
        var id = await AddAsync(title, asin, Shared, filesStayInPlace: true);
        var import = await ImportAsync(id, "none", audio);
        Assert.All(import["results"]!.AsArray(), result => Assert.True((bool)result!["success"]!, result.ToJsonString()));
        return id;
    }

    private Task<JsonNode> ImportAsync(int id, string action, params string[] audio) =>
        Host.SendJsonAsync(HttpMethod.Post, "/api/v1/library/manual-import", new
        {
            path = Shared,
            mode = "interactive",
            action,
            includeCompanionFiles = false,
            cleanupEmptySourceFolders = false,
            items = audio.Select(fullPath => new { fullPath, matchedAudiobookId = id }),
        });

    private async Task<JsonNode> OrganizeAsync(int audiobookId)
    {
        var preview = await Host.SendJsonAsync(HttpMethod.Post, $"/api/v1/library/{audiobookId}/rename/preview");
        Assert.True((bool)preview["folderChanged"]!, preview.ToJsonString());
        return await Host.SendJsonAsync(HttpMethod.Post, $"/api/v1/library/{audiobookId}/rename", preview);
    }
}
