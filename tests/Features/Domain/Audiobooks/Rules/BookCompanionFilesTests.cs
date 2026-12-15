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
    [InlineData("cover.jpg", true)]
    [InlineData(".DS_Store", true)]
    [InlineData("._Book.m4b", true)]
    public void MayBeDeletedWithBook_KeepsWhatMayBeAnotherBook(string name, bool expected) =>
        Assert.Equal(expected, BookCompanionFiles.MayBeDeletedWithBook(
            Path.Join("Author", name), folderWasMadeForBook: false));

    [Theory]
    [InlineData(true, "cover.jpg", "Other.zip")]
    [InlineData(true, "Other.m4b")]
    [InlineData(true, "One.epub", "Two.epub")]
    [InlineData(false, "cover.jpg", "One.epub", "One.mobi", "metadata.json", "notes.dat")]
    public void FolderHoldsOtherBooks_LooksForAudioArchivesAndSeveralEbooks(bool expected, params string[] names) =>
        Assert.Equal(expected, BookCompanionFiles.FolderHoldsOtherBooks(names));

    [Theory]
    [InlineData("Title.jpg", true)]
    [InlineData("Title.m4b.cue", true)]
    [InlineData("Title 2.jpg", false)]
    [InlineData("Title.zip", false)]
    public void IsNamedAfterBook_NeedsTheBooksOwnName(string name, bool expected) =>
        Assert.Equal(expected, BookCompanionFiles.IsNamedAfterBook(
            Path.Join("Author", name), [Path.Join("Author", "Title.m4b")], StringComparer.Ordinal));
}
