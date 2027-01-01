using System.Text.Json;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

public enum AbookLinkRequest { Lookup, Unlock, Check }

/// <summary>
/// Keeps Listenarr well within what abook.link allows. Every request asks here first, whatever it is for, and what was
/// used is kept on disk so that a restart does not start the count again.
/// </summary>
public sealed class AbookLinkBudget(TimeProvider clock, string? file, ILogger<AbookLinkBudget> logger)
{
    /// <summary>The site allows 25 lookups in 5 minutes.</summary>
    public const int MostInFiveMinutes = 10;
    public const int MostRequestsADay = 200;

    /// <summary>The site allows 50.</summary>
    public const int MostUnlocksADay = 25;

    /// <summary>What lookups must leave for the unlocks.</summary>
    private const int KeptForUnlocks = MostUnlocksADay;

    /// <summary>A book takes a search or two, a page or two and an unlock.</summary>
    private const int RequestsForABook = 5;
    private const int MostErrors = 5;
    private const int MostSlowDowns = 2;
    private const int MostMisses = 3;

    /// <summary>How long a book is left alone after it was looked up.</summary>
    public static readonly TimeSpan BookRest = TimeSpan.FromDays(30);

    private static readonly TimeSpan Burst = TimeSpan.FromMinutes(5);
    private static readonly TimeSpan Day = TimeSpan.FromHours(24);
    private static readonly TimeSpan OutageWait = TimeSpan.FromMinutes(30);
    private static readonly TimeSpan ShortestSlowDown = TimeSpan.FromHours(1);
    private static readonly JsonSerializerOptions JsonOptions = new(JsonSerializerDefaults.Web);

    private sealed class Ledger
    {
        public List<DateTimeOffset> Requests { get; set; } = [];
        public List<DateTimeOffset> Unlocks { get; set; } = [];
        public List<DateTimeOffset> SlowDowns { get; set; } = [];
        public int Errors { get; set; }
        public int Misses { get; set; }
        public int Outages { get; set; }
        public DateTimeOffset? PausedUntil { get; set; }
        public string? PausedBecause { get; set; }
        public Dictionary<int, DateTimeOffset> LookedUp { get; set; } = [];
    }

    private readonly Lock _gate = new();
    private Ledger? _ledger;

    /// <summary>Why no book can be had from abook.link at the moment, or null.</summary>
    public string? Reason
    {
        get
        {
            lock (_gate)
            {
                var ledger = Current();
                return ledger.PausedUntil != null ? ledger.PausedBecause
                    : ledger.Unlocks.Count >= MostUnlocksADay ? NoUnlocksLeft(ledger)
                    : null;
            }
        }
    }

    public AbookLinkUsage Usage
    {
        get
        {
            lock (_gate)
            {
                var ledger = Current();
                return new AbookLinkUsage(
                    ledger.Requests.Count,
                    MostRequestsADay,
                    ledger.Unlocks.Count,
                    MostUnlocksADay,
                    ledger.LookedUp.Count,
                    ledger.PausedUntil,
                    ledger.PausedUntil == null ? null : ledger.PausedBecause);
            }
        }
    }

    /// <summary>Whether a book can be looked up and unlocked without running into a limit halfway.</summary>
    public bool HasRoomForABook
    {
        get
        {
            lock (_gate)
            {
                var ledger = Current();
                return ledger.PausedUntil == null
                    && ledger.Unlocks.Count < MostUnlocksADay
                    && InBurst(ledger) + RequestsForABook <= MostInFiveMinutes
                    && ledger.Requests.Count + RequestsForABook <= MostRequestsADay - KeptForUnlocks;
            }
        }
    }

    /// <summary>Counts a request that is about to be made, or refuses it.</summary>
    public void Take(AbookLinkRequest request)
    {
        lock (_gate)
        {
            var ledger = Current();
            var now = clock.GetUtcNow();
            if (ledger.PausedUntil is { } until)
            {
                throw HeldBack(ledger.PausedBecause!, until - now);
            }

            if (request == AbookLinkRequest.Unlock && ledger.Unlocks.Count >= MostUnlocksADay)
            {
                throw HeldBack(NoUnlocksLeft(ledger), ledger.Unlocks[0] + Day - now);
            }

            if (ledger.Requests.Count >= (request == AbookLinkRequest.Lookup ? MostRequestsADay - KeptForUnlocks : MostRequestsADay))
            {
                var wait = ledger.Requests[0] + Day - now;
                throw HeldBack($"Listenarr has asked abook.link as often as it may in a day. Try again {InWords(wait)}.", wait);
            }

            if (InBurst(ledger) >= MostInFiveMinutes)
            {
                var wait = ledger.Requests[^MostInFiveMinutes] + Burst - now;
                throw HeldBack($"Listenarr asks abook.link at most {MostInFiveMinutes} times in 5 minutes. Try again {InWords(wait)}.", wait);
            }

            ledger.Requests.Add(now);
            if (request == AbookLinkRequest.Unlock)
            {
                ledger.Unlocks.Add(now);
            }

            Save(ledger);
        }
    }

    public void Answered()
    {
        lock (_gate)
        {
            var ledger = Current();
            if (ledger.Errors > 0)
            {
                ledger.Errors = 0;
                Save(ledger);
            }
        }
    }

    /// <summary>Takes note of a refusal or an error, and waits accordingly.</summary>
    /// <returns>Why abook.link must be turned off, or null when waiting is enough.</returns>
    public string? Refused(AbookLinkException problem, AbookLinkRequest request)
    {
        lock (_gate)
        {
            var ledger = Current();
            var now = clock.GetUtcNow();
            string? stop = null;
            switch (problem.Problem)
            {
                case AbookLinkProblem.TooManyRequests or AbookLinkProblem.UnlockLimit:
                    ledger.SlowDowns.Add(now);
                    var asked = problem.RetryAfter ?? (problem.Problem == AbookLinkProblem.UnlockLimit ? Day : ShortestSlowDown);
                    Pause(ledger, asked > ShortestSlowDown ? asked : ShortestSlowDown, problem.Message);
                    if (ledger.SlowDowns.Count >= MostSlowDowns)
                    {
                        ledger.SlowDowns.Clear();
                        stop = "abook.link asked Listenarr to slow down twice within a day, so Listenarr turned it off.";
                    }

                    break;
                case AbookLinkProblem.KeyRefused when request != AbookLinkRequest.Check:
                    stop = $"{problem.Message} Listenarr turned abook.link off.";
                    break;
                case AbookLinkProblem.Unreachable:
                    ledger.Errors++;
                    Pause(ledger, OutageWait * Math.Pow(2, ledger.Errors - 1), problem.Message);
                    if (ledger.Errors >= MostErrors)
                    {
                        ledger.Errors = 0;
                        stop = $"abook.link gave an error {MostErrors} times in a row, so Listenarr turned it off.";
                    }

                    break;
                default:
                    ledger.Errors = 0;
                    break;
            }

            Save(ledger);
            return stop;
        }
    }

    /// <summary>Takes note of whether the files of an unlocked release were found.</summary>
    /// <returns>Why abook.link must be turned off, or null.</returns>
    public string? FilesLookedFor(bool found)
    {
        lock (_gate)
        {
            var ledger = Current();
            ledger.Outages = 0;
            ledger.Misses = found ? 0 : ledger.Misses + 1;
            var stop = ledger.Misses >= MostMisses;
            if (stop)
            {
                ledger.Misses = 0;
            }

            Save(ledger);
            return stop
                ? $"The files of {MostMisses} unlocked books in a row could not be found, so Listenarr turned abook.link off. "
                    + "The list of books whose files were not found shows what was searched for."
                : null;
        }
    }

    /// <summary>The sites with the files do not answer, so an unlock now would be wasted.</summary>
    /// <returns>Why abook.link must be turned off, or null when waiting is enough.</returns>
    public string? FilesCannotBeFound(string reason)
    {
        lock (_gate)
        {
            var ledger = Current();
            ledger.Outages++;
            Pause(ledger, OutageWait * Math.Pow(2, ledger.Outages - 1), reason);
            var stop = ledger.Outages >= MostErrors;
            if (stop)
            {
                ledger.Outages = 0;
            }

            Save(ledger);
            return stop
                ? $"The sites with the files could not be searched {MostErrors} times in a row, so Listenarr turned abook.link off."
                : null;
        }
    }

    /// <summary>When a book was looked up, if that was within the last 30 days.</summary>
    public DateTimeOffset? LookedUpAt(int bookId)
    {
        lock (_gate)
        {
            return Current().LookedUp.TryGetValue(bookId, out var at) ? at : null;
        }
    }

    public void MarkLookedUp(int bookId, bool lookedUp = true)
    {
        lock (_gate)
        {
            var ledger = Current();
            if (lookedUp)
            {
                ledger.LookedUp[bookId] = clock.GetUtcNow();
            }
            else
            {
                ledger.LookedUp.Remove(bookId);
            }

            Save(ledger);
        }
    }

    internal static string InWords(TimeSpan? wait) => wait switch
    {
        null => "later",
        { TotalMinutes: < 2 } => "in a minute",
        { TotalHours: < 2 } => $"in {Math.Ceiling(wait.Value.TotalMinutes)} minutes",
        _ => $"in {Math.Ceiling(wait.Value.TotalHours)} hours"
    };

    private static AbookLinkException HeldBack(string reason, TimeSpan wait) => new(AbookLinkProblem.HeldBack, reason, wait);

    private string NoUnlocksLeft(Ledger ledger) =>
        $"Listenarr unlocks at most {MostUnlocksADay} books a day at abook.link. Try again {InWords(ledger.Unlocks[0] + Day - clock.GetUtcNow())}.";

    private int InBurst(Ledger ledger)
    {
        var since = clock.GetUtcNow() - Burst;
        return ledger.Requests.Count(at => at > since);
    }

    // A short pause for an outage must not cut short a longer one that the site asked for.
    private void Pause(Ledger ledger, TimeSpan wait, string reason)
    {
        var until = clock.GetUtcNow() + wait;
        if (ledger.PausedUntil is not { } current || until > current)
        {
            ledger.PausedUntil = until;
            ledger.PausedBecause = reason;
        }
    }

    private Ledger Current()
    {
        var ledger = _ledger ??= Load();
        var now = clock.GetUtcNow();
        ledger.Requests.RemoveAll(at => now - at >= Day);
        ledger.Unlocks.RemoveAll(at => now - at >= Day);
        ledger.SlowDowns.RemoveAll(at => now - at >= Day);
        foreach (var old in ledger.LookedUp.Where(entry => now - entry.Value >= BookRest).Select(entry => entry.Key).ToList())
        {
            ledger.LookedUp.Remove(old);
        }

        if (ledger.PausedUntil <= now)
        {
            ledger.PausedUntil = null;
            ledger.PausedBecause = null;
        }

        return ledger;
    }

    private Ledger Load()
    {
        if (file == null || !File.Exists(file))
        {
            return new Ledger();
        }

        try
        {
            return JsonSerializer.Deserialize<Ledger>(File.ReadAllText(file), JsonOptions) ?? new Ledger();
        }
        catch (Exception exception) when (exception is JsonException or IOException or UnauthorizedAccessException)
        {
            // Not knowing what was used today, the safe thing is to use nothing until tomorrow.
            logger.LogWarning(exception, "Could not read what was used at abook.link, so it is left alone for a day");
            return new Ledger
            {
                PausedUntil = clock.GetUtcNow() + Day,
                PausedBecause = "Listenarr lost count of its requests to abook.link, so it leaves the site alone for a day."
            };
        }
    }

    private void Save(Ledger ledger)
    {
        if (file == null)
        {
            return;
        }

        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(file)!);
            var temporary = $"{file}.new";
            File.WriteAllText(temporary, JsonSerializer.Serialize(ledger, JsonOptions));
            File.Move(temporary, file, overwrite: true);
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            logger.LogWarning(exception, "Could not save what was used at abook.link");
        }
    }
}
