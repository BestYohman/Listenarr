using Listenarr.Infrastructure.Search.Providers.AbookLink;
using Listenarr.Tests.Common;
using Microsoft.Extensions.Logging.Abstractions;

namespace Listenarr.Tests.Features.Infrastructure.Search.Providers.AbookLink;

[Trait("Name", nameof(AbookLinkScheduleTests))]
[Trait("Category", "AbookLink")]
public sealed class AbookLinkScheduleTests : BaseTests
{
    private readonly AbookLinkBudgetTests.ManualClock _clock = new();

    [Fact]
    public void IsDue_ComesAtAnotherMomentEachTimeAndNeverSoonAfterMidnight()
    {
        var schedule = new AbookLinkSchedule(_clock);
        var starts = new List<DateTimeOffset>();
        for (var minute = 0; minute < 30 * 24 * 60; minute++)
        {
            if (schedule.IsDue())
            {
                starts.Add(_clock.GetUtcNow());
            }

            _clock.Pass(TimeSpan.FromMinutes(1));
        }

        var gaps = starts.Zip(starts.Skip(1), (one, other) => (other - one).TotalMinutes).ToList();
        // Enough for all the unlocks of a day, also when some books are not on the site.
        Assert.InRange(gaps.Count / 30, AbookLinkBudget.MostUnlocksADay + 1, 40);
        Assert.All(gaps, gap => Assert.True(gap >= 20));
        Assert.True(gaps.Distinct().Count() > 30);
        Assert.All(starts, start => Assert.True(start.TimeOfDay >= AbookLinkSchedule.ShortestQuiet));
        // Midnight here is another one than that of the sites.
        Assert.All(starts, start => Assert.True(
            TimeZoneInfo.ConvertTime(start, _clock.LocalTimeZone).TimeOfDay >= AbookLinkSchedule.ShortestQuiet));
        Assert.True(starts.GroupBy(start => start.Date).Select(day => day.Min().TimeOfDay).Distinct().Count() > 10);
    }

    [Fact]
    public void IsDue_TurnedOnAgain_DoesNotStartAtOnce()
    {
        var schedule = new AbookLinkSchedule(_clock);
        schedule.IsDue();
        schedule.Stop();
        _clock.Pass(TimeSpan.FromHours(6));

        Assert.False(schedule.IsDue());
        Assert.True(schedule.Next > _clock.GetUtcNow());
    }

    [Fact]
    public void IsDue_ComputerSlept_ChoosesAnotherMoment()
    {
        var schedule = new AbookLinkSchedule(_clock);
        schedule.IsDue();
        _clock.Pass(TimeSpan.FromHours(8));

        Assert.False(schedule.IsDue());
        Assert.True(schedule.Next > _clock.GetUtcNow());
    }

    [Fact]
    public void AskNow_IsDueOnce()
    {
        var schedule = new AbookLinkSchedule(_clock);
        schedule.AskNow();

        Assert.True(schedule.IsDue());
        Assert.False(schedule.IsDue());
    }

    [Fact]
    public void Report_KeepsTheLastTen()
    {
        var schedule = new AbookLinkSchedule(_clock);
        for (var book = 1; book <= 12; book++)
        {
            schedule.Report($"Book {book}", "Sent.");
        }

        Assert.Equal(10, schedule.Latest.Count);
        Assert.Equal("Book 12", schedule.Latest[0].Title);
    }

    [Fact]
    public void FirstList_IsKeptAcrossARestart()
    {
        var file = Path.Join(FileService.GetTempDirectory("first"), "abook-link-first.json");
        var one = new AbookLinkFirst(1, "One");
        var two = new AbookLinkFirst(2, "Two");
        var list = new AbookLinkFirstList(file, NullLogger<AbookLinkFirstList>.Instance);
        list.Replace([one, two, one, new AbookLinkFirst(0, "Nothing"), new AbookLinkFirst(3, "Three")]);
        list.MoveToEnd(one);
        list.Remove(two);

        Assert.Equal(
            [new AbookLinkFirst(3, "Three"), one],
            new AbookLinkFirstList(file, NullLogger<AbookLinkFirstList>.Instance).Items);
    }
}
