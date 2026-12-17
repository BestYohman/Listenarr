using System.Globalization;
using System.IO.Compression;
using System.Text;
using System.Text.RegularExpressions;
using System.Xml;
using System.Xml.Linq;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>An NZB: the list of Usenet posts that make up a download.</summary>
public sealed partial class NzbDocument
{
    // Recovery files make up for about this much that is missing.
    private const double EnoughParts = 0.9;
    private const double EnoughOfSize = 0.7;

    private readonly XDocument _document;

    private NzbDocument(byte[] content, XDocument document)
    {
        Content = content;
        _document = document;
        var files = document.Root!.Elements().Where(element => element.Name.LocalName == "file").ToList();
        Subjects = [.. files.Select(file => (string?)file.Attribute("subject") ?? string.Empty)];
        foreach (var (file, subject) in files.Zip(Subjects))
        {
            var segments = file.Descendants().Where(element => element.Name.LocalName == "segment").ToList();
            Size += segments.Sum(segment => Number((string?)segment.Attribute("bytes")));
            Parts += segments.Count;
            ExpectedParts += Math.Max(
                segments.Count,
                PartCount().Matches(subject) is { Count: > 0 } counts ? Number(counts[^1].Groups[1].Value) : 0);
        }
    }

    public byte[] Content { get; }
    public long Size { get; }
    private IReadOnlyList<string> Subjects { get; }
    private long Parts { get; }
    private long ExpectedParts { get; }

    public static NzbDocument? TryRead(byte[] content)
    {
        try
        {
            var plain = content is [0x1F, 0x8B, ..] ? Unzip(content) : content;
            using var reader = XmlReader.Create(
                new MemoryStream(plain),
                // NZB files name a document type on the web, which is not needed and must not be fetched.
                new XmlReaderSettings { DtdProcessing = DtdProcessing.Ignore, XmlResolver = null });
            var document = XDocument.Load(reader);
            return document.Root?.Name.LocalName == "nzb" ? new NzbDocument(plain, document) : null;
        }
        catch (Exception exception) when (exception is XmlException or InvalidDataException)
        {
            return null;
        }
    }

    /// <summary>
    /// Whether this is the release that was looked for, and enough of it is left. The search sites also return
    /// posts that only share some words, and posts that are a small part of the whole.
    /// </summary>
    public bool Holds(string searchString, long expectedSize)
    {
        var wanted = Letters(searchString);
        return Parts > 0
            && wanted.Length > 0
            && Subjects.Any(subject => Letters(subject).Contains(wanted, StringComparison.Ordinal))
            && Parts >= ExpectedParts * EnoughParts
            && Size >= expectedSize * EnoughOfSize;
    }

    public byte[] WithPassword(string password)
    {
        var document = new XDocument(_document);
        var root = document.Root!;
        var head = root.Elements().FirstOrDefault(element => element.Name.LocalName == "head");
        if (head == null)
        {
            head = new XElement(root.Name.Namespace + "head");
            root.AddFirst(head);
        }

        head.AddFirst(new XElement(root.Name.Namespace + "meta", new XAttribute("type", "password"), password));
        using var stream = new MemoryStream();
        using (var writer = XmlWriter.Create(stream, new XmlWriterSettings { Encoding = new UTF8Encoding(false) }))
        {
            document.Save(writer);
        }

        return stream.ToArray();
    }

    private static byte[] Unzip(byte[] content)
    {
        using var source = new GZipStream(new MemoryStream(content), CompressionMode.Decompress);
        using var target = new MemoryStream();
        source.CopyTo(target);
        return target.ToArray();
    }

    private static string Letters(string text) =>
        string.Concat(text.Where(char.IsLetterOrDigit)).ToUpperInvariant();

    private static long Number(string? text) =>
        long.TryParse(text, NumberStyles.None, CultureInfo.InvariantCulture, out var number) ? number : 0;

    [GeneratedRegex(@"\(\d+/(\d{1,7})\)")]
    private static partial Regex PartCount();
}
