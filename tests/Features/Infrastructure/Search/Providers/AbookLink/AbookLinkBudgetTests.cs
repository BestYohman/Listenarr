using Listenarr.Infrastructure.Search.Providers.AbookLink;
using Listenarr.Tests.Common;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.Search.Providers.AbookLink;

[Trait("Name", nameof(AbookLinkBudgetTests))]
[Trait("Category", "AbookLink")]
public sealed class AbookLinkBudgetTests : BaseTests
{
    private readonly ManualClock _clock = new();

    [Fact]
    public void Take_StopsAtTenRequestsInFiveMinutes()
    {
        var budget = Budget();
        for (var request = 0; request < 10; request++)
        {
            budget.Take(AbookLinkRequest.Lookup);
        }

        var refused = Assert.Throws<AbookLinkException>(() => budget.Take(AbookLinkRequest.Lookup));
        Assert.Equal(AbookLinkProblem.HeldBack, refused.Problem);
        Assert.False(budget.HasRoomForABook);

        _clock.Pass(TimeSpan.FromMinutes(5));
        budget.Take(AbookLinkRequest.Lookup);
    }

    [Fact]
    public void Take_LookupsLeaveRoomForUnlocksInADay()
    {
        var budget = Budget();
        var lookups = 0;
        while (TryTake(budget, AbookLinkRequest.Lookup))
        {
            lookups++;
            _clock.Pass(TimeSpan.FromMinutes(1));
        }

        Assert.Equal(AbookLinkBudget.MostRequestsADay - AbookLinkBudget.MostUnlocksADay, lookups);
        Assert.False(budget.HasRoomForABook);
        budget.Take(AbookLinkRequest.Unlock);
    }

    [Fact]
    public void Take_UnlocksTwentyFiveBooksADay()
    {
        var budget = Budget();
        for (var unlock = 0; unlock < 25; unlock++)
        {
            budget.Take(AbookLinkRequest.Unlock);
            _clock.Pass(TimeSpan.FromMinutes(1));
        }

        Assert.False(TryTake(budget, AbookLinkRequest.Unlock));
        Assert.Contains("25 books a day", budget.Reason, StringComparison.Ordinal);
        Assert.False(budget.HasRoomForABook);

        _clock.Pass(TimeSpan.FromHours(24));
        Assert.Null(budget.Reason);
        Assert.True(TryTake(budget, AbookLinkRequest.Unlock));
    }

    [Fact]
    public void Budget_IsKeptAcrossARestart()
    {
        var file = Path.Join(FileService.GetTempDirectory("budget"), "abook-link.json");
        var budget = Budget(file);
        budget.Take(AbookLinkRequest.Unlock);
        budget.MarkLookedUp(5);

        var restarted = Budget(file);

        Assert.Equal(1, restarted.Usage.RequestsToday);
        Assert.Equal(1, restarted.Usage.UnlocksToday);
        Assert.Equal(_clock.GetUtcNow(), restarted.LookedUpAt(5));
        _clock.Pass(AbookLinkBudget.BookRest);
        Assert.Null(restarted.LookedUpAt(5));
    }

    [Fact]
    public void Budget_UnreadableFile_LeavesTheSiteAloneForADay()
    {
        var file = Path.Join(FileService.GetTempDirectory("budget"), "abook-link.json");
        File.WriteAllText(file, "not json");
        var budget = Budget(file);

        Assert.False(TryTake(budget, AbookLinkRequest.Lookup));
        _clock.Pass(TimeSpan.FromHours(24));
        Assert.True(TryTake(budget, AbookLinkRequest.Lookup));
    }

    [Fact]
    public void Refused_AskedToSlowDown_WaitsAndTheSecondTimeStops()
    {
        var budget = Budget();
        var slowDown = new AbookLinkException(AbookLinkProblem.TooManyRequests, "Slow down", TimeSpan.FromSeconds(30));

        Assert.Null(budget.Refused(slowDown, AbookLinkRequest.Lookup));
        Assert.Equal("Slow down", budget.Reason);
        _clock.Pass(TimeSpan.FromMinutes(59));
        Assert.False(TryTake(budget, AbookLinkRequest.Check));
        _clock.Pass(TimeSpan.FromMinutes(1));
        Assert.True(TryTake(budget, AbookLinkRequest.Check));

        Assert.Contains("twice", budget.Refused(slowDown, AbookLinkRequest.Lookup), StringComparison.Ordinal);
    }

    [Fact]
    public void Refused_ErrorsWaitLongerEachTimeAndThenStop()
    {
        var budget = Budget();
        var error = new AbookLinkException(AbookLinkProblem.Unreachable, "Error");

        Assert.Null(budget.Refused(error, AbookLinkRequest.Lookup));
        _clock.Pass(TimeSpan.FromMinutes(30));
        Assert.Null(budget.Refused(error, AbookLinkRequest.Lookup));
        _clock.Pass(TimeSpan.FromMinutes(30));
        Assert.Equal("Error", budget.Reason);
        Assert.Null(budget.Refused(error, AbookLinkRequest.Lookup));
        Assert.Null(budget.Refused(error, AbookLinkRequest.Lookup));
        Assert.Contains("5 times in a row", budget.Refused(error, AbookLinkRequest.Lookup), StringComparison.Ordinal);
    }

    [Fact]
    public void Refused_ShortOutage_DoesNotShortenWhatTheSiteAskedFor()
    {
        var budget = Budget();
        budget.Refused(new AbookLinkException(AbookLinkProblem.UnlockLimit, "The limit", TimeSpan.FromHours(3)), AbookLinkRequest.Unlock);

        budget.FilesCannotBeFound("An outage");

        Assert.Equal("The limit", budget.Reason);
    }

    [Fact]
    public void FilesCannotBeFound_WaitsLongerEachTimeAndThenStops()
    {
        var budget = Budget();
        Assert.Null(budget.FilesCannotBeFound("An outage"));
        _clock.Pass(TimeSpan.FromMinutes(30));
        Assert.Null(budget.Reason);
        Assert.Null(budget.FilesCannotBeFound("An outage"));
        _clock.Pass(TimeSpan.FromMinutes(30));
        Assert.Equal("An outage", budget.Reason);

        // A site that answers starts the count again, whether it had the files or not.
        Assert.Null(budget.FilesLookedFor(found: false));
        for (var outage = 1; outage < 5; outage++)
        {
            Assert.Null(budget.FilesCannotBeFound("An outage"));
        }

        Assert.Contains("5 times in a row", budget.FilesCannotBeFound("An outage"), StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("Example Name_ABOOK", "Example Name")]
    [InlineData("abook.link - Example123", "Example123")]
    [InlineData("abook.ws-Example123", "Example123")]
    [InlineData("ABOOK.WS - Example123_abook", "Example123")]
    [InlineData("Example.Name.2024", "Example.Name.2024")]
    [InlineData("Example ABOOKSHELF", "Example ABOOKSHELF")]
    [InlineData("\"Example &amp; Name\"", "Example & Name")]
    [InlineData("abook.link", "abook.link")]
    public void Clean_TakesOffTheMarksOfTheSite(string searchString, string expected) =>
        Assert.Equal(expected, UsenetSearchString.Clean(searchString));

    private static bool TryTake(AbookLinkBudget budget, AbookLinkRequest request)
    {
        try
        {
            budget.Take(request);
            return true;
        }
        catch (AbookLinkException)
        {
            return false;
        }
    }

    private AbookLinkBudget Budget(string? file = null) => new(_clock, file, NullLogger<AbookLinkBudget>.Instance);

    internal sealed class ManualClock : TimeProvider
    {
        private DateTimeOffset _now = new(2026, 12, 31, 12, 0, 0, TimeSpan.Zero);

        public void Pass(TimeSpan time) => _now += time;

        public override TimeZoneInfo LocalTimeZone { get; } =
            TimeZoneInfo.CreateCustomTimeZone("Test", TimeSpan.FromHours(-5), "Test", "Test");

        public override DateTimeOffset GetUtcNow() => _now;
    }
}
