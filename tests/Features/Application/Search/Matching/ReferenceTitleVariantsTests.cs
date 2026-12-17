using Listenarr.Application.Search.Matching;
using Listenarr.Tests.Common;

namespace Listenarr.Tests.Features.Application.Search.Matching;

[Trait("Name", nameof(ReferenceTitleVariantsTests))]
[Trait("Category", "Application")]
public sealed class ReferenceTitleVariantsTests : BaseTests
{
    private const string FullCastBook = "Harry Potter and the Deathly Hallows (Full-Cast Edition)";
    private const string FirstBook = "Harry Potter and the Sorcerer's Stone, Book 1";

    [Theory]
    // A full-cast recording, however the release writes it, and no other recording.
    [InlineData(FullCastBook, "J.K. Rowling", "7", "J.K. Rowling - Harry Potter #07 - Harry Potter And The Deathly Hallows [Full-Cast]", true)]
    [InlineData(FullCastBook, "J.K. Rowling", "7", "Harry Potter and the Deathly Hallows (Full Cast Edition) - J.K. Rowling [M4B]", true)]
    [InlineData(FullCastBook, "J.K. Rowling", "7", "J.K. Rowling - Harry Potter and the Deathly Hallows [M4B]", false)]
    [InlineData("Harry Potter and the Deathly Hallows", "J.K. Rowling", "7", "J.K. Rowling - Harry Potter and the Deathly Hallows [Full-Cast]", false)]
    // The place in the series, with or without the number in the release.
    [InlineData(FirstBook, "J.K. Rowling", "1", "J.K. Rowling - Harry Potter 01 - Harry Potter and the Sorcerer's Stone", true)]
    [InlineData(FirstBook, "J.K. Rowling", "1", "J.K. Rowling - Harry Potter and the Sorcerer's Stone [M4B]", true)]
    [InlineData(FirstBook, "J.K. Rowling", "1", "J.K. Rowling - Harry Potter 02 - Harry Potter and the Sorcerer's Stone", false)]
    [InlineData(FirstBook, "J.K. Rowling", "2", "J.K. Rowling - Harry Potter and the Sorcerer's Stone [M4B]", false)]
    // Spelling.
    [InlineData("Legends & Lattes", "Travis Baldree", "1", "Travis Baldree - Legends and Lattes [M4B]", true)]
    [InlineData("Pride and Prejudice", "Jane Austen", null, "Jane Austen - Pride & Prejudice [M4B]", true)]
    [InlineData("The Lion, the Witch and the Wardrobe", "C.S. Lewis", null, "C.S. Lewis - The Lion the Witch and the Wardrobe [M4B]", true)]
    [InlineData("Mr. Mercedes", "Stephen King", null, "Stephen King - Mr Mercedes [M4B]", true)]
    [InlineData("Les Misérables", "Victor Hugo", null, "Victor Hugo - Les Miserables [M4B]", true)]
    [InlineData("Dune (Unabridged)", "Frank Herbert", "1", "Frank Herbert - Dune [M4B]", true)]
    [InlineData("Dune (Unabridged)", "Frank Herbert", "1", "Frank Herbert - Dune Messiah [M4B]", false)]
    // A piece of the book, or a dramatization of it, is not the book.
    [InlineData("The Way of Kings", "Brandon Sanderson", "1", "Brandon Sanderson - The Way of Kings, Part 1 [M4B]", false)]
    [InlineData("The Way of Kings", "Brandon Sanderson", "1", "Brandon Sanderson - The Way of Kings [GraphicAudio]", false)]
    [InlineData("The Way of Kings", "Brandon Sanderson", "1", "Brandon Sanderson - The Way of Kings, Book 1 [M4B]", true)]
    public void ReleaseIsAcceptedOnlyForItsOwnBook(string title, string author, string? number, string release, bool expected)
    {
        var book = new Audiobook
        {
            Title = title,
            Authors = [author],
            Series = title.StartsWith("Harry", StringComparison.Ordinal) ? "Harry Potter" : "The Series",
            SeriesNumber = number
        };

        Assert.Equal(expected, IsAccepted(book, new SearchResult { Title = release }));
    }

    [Theory]
    [InlineData("(Jim Dale)", null, true)]
    [InlineData("(Stephen Fry)", null, false)]
    [InlineData("[M4B]", "Jim Dale", true)]
    [InlineData("[M4B]", "James Dale", true)]
    [InlineData("[M4B]", "Stephen Fry", false)]
    [InlineData("[M4B]", "Full Cast", true)]
    public void NarratorOfTheReleaseHasToBeTheOneOfTheBook(string tag, string? narrator, bool expected)
    {
        var book = new Audiobook { Title = "The Book", Authors = ["Ann Writer"], Narrators = ["Jim Dale"] };

        Assert.Equal(expected, IsAccepted(book, new SearchResult { Title = $"Ann Writer - The Book {tag}", Narrator = narrator }));
    }

    private static bool IsAccepted(Audiobook book, SearchResult release)
    {
        var target = BookMatchContext.From(book, catalog: TestAnnotationCatalog.Current);
        var identity = new BookIdentityMatcher().Evaluate(target, BookIdentityMatcher.Snapshot(release));
        return identity.IsConfirmed && AutomaticCompatibilityPolicy.Evaluate(target, release, identity).IsCompatible;
    }
}
