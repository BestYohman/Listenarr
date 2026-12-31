using System.Globalization;
using System.Net;
using System.Text.RegularExpressions;
using System.Xml;
using System.Xml.Linq;
using Listenarr.Infrastructure.Search.Providers.AbookLink;

namespace Listenarr.Infrastructure.Search.Providers.NzbKing;

/// <summary>A post that NZBKing can make an NZB of.</summary>
public sealed record NzbKingPost(string Id, long Size);

/// <summary>Reads the answer of NZBKing's search feed.</summary>
/// <param name="Entries">How many entries the feed has.</param>
/// <param name="Posts">Those that name a post.</param>
internal sealed partial record NzbKingFeed(int Entries, IReadOnlyList<NzbKingPost> Posts)
{
    /// <summary>Null when the text is no feed.</summary>
    public static NzbKingFeed? TryRead(string text)
    {
        try
        {
            using var reader = XmlReader.Create(
                new StringReader(text.TrimStart('\uFEFF', ' ', '\r', '\n')),
                new XmlReaderSettings { DtdProcessing = DtdProcessing.Ignore, XmlResolver = null });
            var root = XDocument.Load(reader).Root;
            if (root?.Name.LocalName is not ("rss" or "feed" or "RDF"))
            {
                return null;
            }

            var entries = root.Descendants().Where(element => element.Name.LocalName is "item" or "entry").ToList();
            return new NzbKingFeed(entries.Count, [.. entries.Select(ReadPost).OfType<NzbKingPost>().DistinctBy(post => post.Id)]);
        }
        catch (XmlException)
        {
            return null;
        }
    }

    private static NzbKingPost? ReadPost(XElement entry)
    {
        var inside = entry.DescendantsAndSelf().ToList();
        // The links say which post it is, wherever the feed puts them.
        var words = inside.SelectMany(element => element.Attributes().Select(attribute => attribute.Value))
            .Concat(inside.Where(element => !element.HasElements).Select(element => element.Value))
            .Select(value => WebUtility.UrlDecode(WebUtility.HtmlDecode(value)))
            .ToList();
        var id = words.Select(value => PostId().Match(value)).FirstOrDefault(match => match.Success);
        if (id == null)
        {
            return null;
        }

        var size = inside.SelectMany(element => element.Attributes())
            .Where(attribute => attribute.Name.LocalName is "length" or "size")
            .Select(attribute => long.TryParse(attribute.Value, NumberStyles.None, CultureInfo.InvariantCulture, out var bytes) ? bytes : 0)
            .Append(words.Max(value => UsenetPostFinder.ReadSize(value)))
            .Max();
        return new NzbKingPost(id.Groups[1].Value, size);
    }

    [GeneratedRegex(@"/(?:details|nzb):([A-Za-z0-9._-]{3,200})(?=[/?#""'\s<]|$)", RegexOptions.IgnoreCase)]
    private static partial Regex PostId();
}
