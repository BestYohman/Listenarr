using System.Text.Json;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>
/// Keeps what abook.link gave for the releases whose files were not found, so that the user can see what was searched for,
/// and so that trying again needs no second unlock. abook.link asks its members to treat both values like a password, so
/// they are encrypted here and never written to the log.
/// </summary>
public sealed class AbookLinkNotFoundList(
    TimeProvider clock,
    ISecretProtector secrets,
    string? file,
    ILogger<AbookLinkNotFoundList> logger)
{
    private const int Most = 200;
    private static readonly TimeSpan Kept = TimeSpan.FromDays(60);
    private static readonly JsonSerializerOptions JsonOptions = new(JsonSerializerDefaults.Web);

    private readonly Lock _gate = new();
    private List<AbookLinkNotFound>? _items;

    public IReadOnlyList<AbookLinkNotFound> Items
    {
        get
        {
            lock (_gate)
            {
                return [.. Current()];
            }
        }
    }

    public void Add(AbookLinkNotFound item)
    {
        lock (_gate)
        {
            var items = Current();
            items.RemoveAll(other => other.Id == item.Id);
            items.Insert(0, item);
            if (items.Count > Most)
            {
                items.RemoveRange(Most, items.Count - Most);
            }

            Save(items);
        }
    }

    public void Remove(long? id)
    {
        lock (_gate)
        {
            var items = Current();
            if (items.RemoveAll(item => id == null || item.Id == id) > 0)
            {
                Save(items);
            }
        }
    }

    private List<AbookLinkNotFound> Current()
    {
        var items = _items ??= Load();
        var oldest = clock.GetUtcNow() - Kept;
        items.RemoveAll(item => item.At < oldest);
        return items;
    }

    private List<AbookLinkNotFound> Load()
    {
        if (file == null || !File.Exists(file))
        {
            return [];
        }

        try
        {
            return JsonSerializer.Deserialize<List<AbookLinkNotFound>>(secrets.Unprotect(File.ReadAllText(file)), JsonOptions) ?? [];
        }
        catch (Exception exception) when (exception is not (OutOfMemoryException or StackOverflowException))
        {
            logger.LogWarning("Could not read the list of books whose files were not found: {Failure}", exception.GetType().Name);
            return [];
        }
    }

    private void Save(List<AbookLinkNotFound> items)
    {
        if (file == null)
        {
            return;
        }

        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(file)!);
            File.WriteAllText(file, secrets.Protect(JsonSerializer.Serialize(items, JsonOptions)));
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            logger.LogWarning("Could not save the list of books whose files were not found: {Failure}", exception.GetType().Name);
        }
    }
}

/// <summary>What the settings page shows about abook.link.</summary>
public sealed class AbookLinkStatus(AbookLinkBudget budget, AbookLinkNotFoundList notFound) : IAbookLinkStatus
{
    public AbookLinkUsage Usage => budget.Usage;

    public IReadOnlyList<AbookLinkNotFound> NotFound => notFound.Items;

    public void Forget(long? id) => notFound.Remove(id);
}
