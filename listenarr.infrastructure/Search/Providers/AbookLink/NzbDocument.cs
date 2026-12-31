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
            HasContent |= !OnlyHelps().IsMatch(subject);
        }

        // "[12/34]" says that there are 34 files. The sites do not always list a post as a whole.
        var numbered = Subjects.Select(subject => FileCount().Match(subject)).Where(match => match.Success).ToList();
        var expectedFiles = numbered.Count == 0 ? 0 : numbered.Max(match => Number(match.Groups["count"].Value));
        var foundFiles = numbered.Select(match => Number(match.Groups["number"].Value)).Distinct().Count();
        var fileShare = expectedFiles > 0 ? Math.Min(1d, (double)foundFiles / expectedFiles) : 1d;
        Completeness = fileShare * (ExpectedParts > 0 ? (double)Parts / ExpectedParts : 0d);
    }

    /// <summary>How much of the post is listed here, from 0 to 1, as far as its own numbering tells.</summary>
    public double Completeness { get; }
    public int FileTotal => Subjects.Count;
    private bool HasContent { get; }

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
    public bool Holds(string searchString, long expectedSize) => FindProblem(searchString, expectedSize) == null;

    /// <summary>Why these files are not the release that was looked for, or null when they are.</summary>
    public string? FindProblem(string searchString, long expectedSize)
    {
        var wanted = Letters(searchString);
        return wanted.Length == 0 || !Subjects.Any(subject => Letters(subject).Contains(wanted, StringComparison.Ordinal))
                ? "other files"
            : Parts == 0 || !HasContent ? "no book files"
            : Parts < ExpectedParts * EnoughParts ? $"only {100 * Parts / ExpectedParts}% of the parts are left"
            : Size < expectedSize * EnoughOfSize ? $"{Size >> 20} MB, where {expectedSize >> 20} MB was expected"
            : null;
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

    [GeneratedRegex(@"\[(?<number>\d{1,5})/(?<count>\d{1,5})\]")]
    private static partial Regex FileCount();

    // Files that only check, repair or describe the others.
    [GeneratedRegex(@"\.(?:par2|nfo|sfv|nzb|srr|srs|jpe?g|png|txt|url)\b", RegexOptions.IgnoreCase)]
    private static partial Regex OnlyHelps();
}
