using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Domain.Audiobooks.Rules;

[Trait("Name", "BookCompanionFilesTests")]
[Trait("Category", "Domain")]
public sealed class BookCompanionFilesTests : BaseTests
{
    [Theory]
    [InlineData("...And Ladies of the Club.m4b", false)]
    [InlineData(".hack.zip", false)]
    [InlineData("Other Book.aax", false)]
    [InlineData("Other Book.epub", false)]
    [InlineData("Other Book.pdf", false)]
    [InlineData("Book.pdf", true)]
    [InlineData("Author.pdf", true)]
    [InlineData("cover.jpg", true)]
    [InlineData(".DS_Store", true)]
    [InlineData("._Book.m4b", true)]
    public void MayBeDeletedWithBook_KeepsWhatMayBeAnotherBook(string name, bool expected) =>
        Assert.Equal(expected, BookCompanionFiles.MayBeDeletedWithBook(
            Path.Join("Author", name),
            folderWasMadeForBook: false,
            [Path.Join("Author", "Book.m4b")],
            StringComparer.Ordinal));

    [Theory]
    [InlineData("Frank Herbert", true, "cover.jpg", "Other.zip")]
    [InlineData("Frank Herbert", true, "Dune Messiah.epub")]
    [InlineData("Frank Herbert", false, "cover.jpg", "Dune.epub", "metadata.json", "notes.dat")]
    [InlineData("Frank Herbert - Dune (1965)", false, "Guide.pdf", "Map.pdf", "Whatever.epub", "cover.jpg")]
    [InlineData("Dune", true, "Dune Messiah.epub", "Children of Dune.epub")]
    [InlineData("Dune", true, "Dune.epub", "Dune Messiah.epub")]
    [InlineData("Dune", false, "Dune.epub", "Dune.mobi")]
    [InlineData("Dune Saga", true, "Dune Messiah.epub")]
    [InlineData("Frank Herbert", false, "Guide.pdf", "cover.jpg")]
    [InlineData("Frank Herbert", false, "Guide.pdf", "Cooking.pdf")]
    [InlineData("Frank Herbert", false, "Frank Herbert.epub")]
    [InlineData("Dune", true, "Other.m4b")]
    [InlineData("Dunes", true, "Whatever.epub")]
    public void FolderHoldsOtherBooks_LooksForAudioArchivesAndStrangeEbooks(
        string folder, bool expected, params string[] names) =>
        Assert.Equal(expected, BookCompanionFiles.FolderHoldsOtherBooks(
            folder,
            "Dune",
            names.Select(name => Path.Join(folder, name)),
            [Path.Join(folder, "Dune.m4b")],
            StringComparer.Ordinal));

    [Theory]
    [InlineData("Frank Herbert", "Dune Messiah.pdf", true)]
    [InlineData("Frank Herbert", "Dune.pdf", false)]
    [InlineData("Frank Herbert", "cover.jpg", false)]
    [InlineData("Dune (1965)", "Map.pdf", false)]
    public void StaysBehind_AnotherPdfOutsideAFolderForTheBook(string folder, string name, bool expected) =>
        Assert.Equal(expected, BookCompanionFiles.StaysBehind(
            Path.Join(folder, name), folder, "Dune", [Path.Join(folder, "Dune.m4b")], StringComparer.Ordinal));

    [Theory]
    [InlineData("Title.jpg", true)]
    [InlineData("Title.m4b.cue", true)]
    [InlineData("Title 2.jpg", false)]
    [InlineData("Title.zip", false)]
    public void IsNamedAfterBook_NeedsTheBooksOwnName(string name, bool expected) =>
        Assert.Equal(expected, BookCompanionFiles.IsNamedAfterBook(
            Path.Join("Author", name), [Path.Join("Author", "Title.m4b")], StringComparer.Ordinal));
}
