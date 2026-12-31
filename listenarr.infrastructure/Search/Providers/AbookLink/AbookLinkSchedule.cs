namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>
/// When the next book is looked up: at another moment each time, and never right after midnight, when the sites start to
/// count a new day and everything that waited for it starts at once.
/// </summary>
public sealed class AbookLinkSchedule(TimeProvider clock)
{
    public static readonly TimeSpan ShortestGap = TimeSpan.FromMinutes(25);
    public static readonly TimeSpan LongestGap = TimeSpan.FromMinutes(90);
    public static readonly TimeSpan ShortestQuiet = TimeSpan.FromMinutes(45);
    public static readonly TimeSpan LongestQuiet = TimeSpan.FromMinutes(180);
    private static readonly TimeSpan ShortestStart = TimeSpan.FromMinutes(5);

    // The computer slept, or was too busy.
    private static readonly TimeSpan TooLate = TimeSpan.FromMinutes(10);
    private const int MostResults = 10;

    private readonly Lock _gate = new();
    private readonly List<AbookLinkResult> _latest = [];
    private DateTimeOffset? _next;
    private bool _isAsked;

    public DateTimeOffset? Next
    {
        get
        {
            lock (_gate)
            {
                return _next;
            }
        }
    }

    /// <summary>What came of the last books, the last one first.</summary>
    public IReadOnlyList<AbookLinkResult> Latest
    {
        get
        {
            lock (_gate)
            {
                return [.. _latest];
            }
        }
    }

    public void Report(string title, string result)
    {
        lock (_gate)
        {
            _latest.Insert(0, new AbookLinkResult(clock.GetUtcNow(), title, result));
            if (_latest.Count > MostResults)
            {
                _latest.RemoveAt(MostResults);
            }
        }
    }

    /// <summary>The user wants a book now, whatever the time.</summary>
    public void AskNow()
    {
        lock (_gate)
        {
            _next = clock.GetUtcNow();
            _isAsked = true;
        }
    }

    /// <summary>abook.link is off. When it is turned on again, that must not start a book at once.</summary>
    public void Stop()
    {
        lock (_gate)
        {
            _next = null;
            _isAsked = false;
        }
    }

    /// <summary>Whether it is time for a book. If so, the time for the one after it is chosen.</summary>
    public bool IsDue()
    {
        lock (_gate)
        {
            var now = clock.GetUtcNow();
            if (_next is not { } next)
            {
                _next = Choose(now, ShortestStart);
                return false;
            }

            if (now < next)
            {
                return false;
            }

            var isDue = _isAsked || now - next < TooLate;
            _isAsked = false;
            _next = Choose(now, ShortestGap);
            return isDue;
        }
    }

    private DateTimeOffset Choose(DateTimeOffset now, TimeSpan shortest)
    {
        var at = now + AbookLinkPace.Between(shortest, LongestGap);
        // NZBKing counts its days in UTC, and abook.link may as well.
        return AfterMidnight(AfterMidnight(at, TimeZoneInfo.Utc), clock.LocalTimeZone);
    }

    private static DateTimeOffset AfterMidnight(DateTimeOffset at, TimeZoneInfo zone)
    {
        // A book can start a little late, so the last minutes before midnight are too near as well.
        var latest = at + TooLate;
        var sinceMidnight = TimeZoneInfo.ConvertTime(latest, zone).TimeOfDay;
        var quiet = AbookLinkPace.Between(ShortestQuiet, LongestQuiet);
        return sinceMidnight < quiet + TooLate ? latest - sinceMidnight + quiet : at;
    }
}
