using System.Net;
using System.Text.RegularExpressions;

namespace Listenarr.Infrastructure.Search.Providers.AbookLink;

/// <summary>
/// Search strings are given with marks of the site around them, which are not in the names of the files: "Example_ABOOK"
/// is posted as "Example", and so are "abook.link - Example" and "abook.ws-Example". A search with the marks finds nothing.
/// </summary>
internal static partial class UsenetSearchString
{
    public static string Clean(string searchString)
    {
        var text = WebUtility.HtmlDecode(searchString).Trim().Trim('"', '\'', '\u201C', '\u201D').Trim();
        var clean = After().Replace(Before().Replace(text, string.Empty), string.Empty).Trim();
        // One that is nothing but marks is better used as it is.
        return clean.Any(char.IsLetterOrDigit) ? clean : text;
    }

    [GeneratedRegex(@"^(?:www\.)?abook[.\s]?(?:link|ws)[\s\p{Pd}:|_]+", RegexOptions.IgnoreCase)]
    private static partial Regex Before();

    [GeneratedRegex(@"[\s._\p{Pd}]+abook(?:[.\s]?(?:link|ws))?$", RegexOptions.IgnoreCase)]
    private static partial Regex After();
}
