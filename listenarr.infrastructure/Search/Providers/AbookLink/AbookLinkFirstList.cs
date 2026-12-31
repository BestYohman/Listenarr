using System.Text.Json;
using Microsoft.Extensions.Logging;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>
/// The releases the user wants before all others: ones that Listenarr gave up on before it could search NZBKing. Kept on
/// disk, since going through them takes weeks.
/// </summary>
public sealed class AbookLinkFirstList(string? file, ILogger<AbookLinkFirstList> logger)
{
    private static readonly JsonSerializerOptions JsonOptions = new(JsonSerializerDefaults.Web);

    private readonly Lock _gate = new();
    private List<AbookLinkFirst>? _items;

    public IReadOnlyList<AbookLinkFirst> Items
    {
        get
        {
            lock (_gate)
            {
                return [.. _items ??= Load()];
            }
        }
    }

    public void Replace(IEnumerable<AbookLinkFirst> items)
    {
        lock (_gate)
        {
            _items = [.. items.Where(item => item is { AudiobookId: > 0, Title.Length: > 0 }).Distinct()];
            Save(_items);
        }
    }

    public void Remove(AbookLinkFirst item)
    {
        lock (_gate)
        {
            var items = _items ??= Load();
            if (items.Remove(item))
            {
                Save(items);
            }
        }
    }

    /// <summary>Gives the others a turn before this one is tried again.</summary>
    public void MoveToEnd(AbookLinkFirst item)
    {
        lock (_gate)
        {
            var items = _items ??= Load();
            if (items.Remove(item))
            {
                items.Add(item);
                Save(items);
            }
        }
    }

    private List<AbookLinkFirst> Load()
    {
        if (file == null || !File.Exists(file))
        {
            return [];
        }

        try
        {
            return JsonSerializer.Deserialize<List<AbookLinkFirst>>(File.ReadAllText(file), JsonOptions) ?? [];
        }
        catch (Exception exception) when (exception is JsonException or IOException or UnauthorizedAccessException)
        {
            logger.LogWarning(exception, "Could not read the list of books that go first at abook.link");
            return [];
        }
    }

    private void Save(List<AbookLinkFirst> items)
    {
        if (file == null)
        {
            return;
        }

        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(file)!);
            var temporary = $"{file}.new";
            File.WriteAllText(temporary, JsonSerializer.Serialize(items, JsonOptions));
            File.Move(temporary, file, overwrite: true);
        }
        catch (Exception exception) when (exception is IOException or UnauthorizedAccessException)
        {
            logger.LogWarning(exception, "Could not save the list of books that go first at abook.link");
        }
    }
}
