using System.Text.RegularExpressions;
using Listenarr.Domain.Common;

namespace Listenarr.Domain.Audiobooks.Rules
{
    /// <summary>
    /// Decides which untracked files beside an audiobook are its own. A loose book often sits in the
    /// author's folder next to other books, so what lies in the same folder is not proof of anything.
    /// </summary>
    public static class BookCompanionFiles
    {
        // What usually sits beside an audiobook. Anything else, such as a book still in its zip or in a
        // format Listenarr does not import, may be the only copy of something.
        private static readonly HashSet<string> SidecarExtensions = new(StringComparer.OrdinalIgnoreCase)
        {
            ".jpg", ".jpeg", ".png", ".webp", ".gif", ".bmp", ".tif", ".tiff",
            ".nfo", ".opf", ".cue", ".txt", ".json", ".xml", ".html", ".htm", ".url",
            ".log", ".sfv", ".md5", ".m3u", ".m3u8", ".pls", ".db", ".ini",
            ".avif", ".lrc", ".srt", ".vtt", ".nzb", ".par2"
        };

        // In a folder Listenarr made for the book, these came with the book.
        private static readonly HashSet<string> DocumentExtensions = new(StringComparer.OrdinalIgnoreCase)
        {
            ".epub", ".mobi", ".azw", ".azw3", ".pdf", ".doc", ".docx", ".rtf", ".torrent"
        };

        private static readonly HashSet<string> EbookExtensions = new(StringComparer.OrdinalIgnoreCase)
        {
            ".epub", ".mobi", ".azw", ".azw3", ".pdf"
        };

        private static readonly HashSet<string> ArchiveExtensions = new(StringComparer.OrdinalIgnoreCase)
        {
            ".zip", ".rar", ".7z", ".tar", ".gz", ".tgz", ".bz2", ".xz", ".cbz", ".cbr", ".iso"
        };

        // Audiobook formats Listenarr does not import.
        private static readonly HashSet<string> OtherBookExtensions = new(StringComparer.OrdinalIgnoreCase)
        {
            ".aa", ".aax", ".aaxc", ".m4p", ".mka", ".mp2", ".oga", ".spx", ".awb", ".amr"
        };

        /// <summary>Whether a file may be a book, or part of one, in its own right.</summary>
        public static bool MayBeAnotherBook(string path)
        {
            if (IsSystemFile(path))
            {
                return false;
            }

            var extension = Path.GetExtension(path);
            return FileUtils.MayBeAudioPendingProbe(path)
                || ArchiveExtensions.Contains(extension)
                || OtherBookExtensions.Contains(extension);
        }

        /// <summary>
        /// Whether deleting the book's folder may take this untracked file with it. A PDF in a folder that
        /// Listenarr did not make goes only when it has the book's or the folder's name.
        /// </summary>
        public static bool MayBeDeletedWithBook(
            string path,
            bool folderWasMadeForBook,
            IReadOnlyCollection<string> bookFiles,
            StringComparer comparer)
        {
            var extension = Path.GetExtension(path);
            return IsSystemFile(path)
                || SidecarExtensions.Contains(extension)
                || folderWasMadeForBook && DocumentExtensions.Contains(extension)
                || extension.Equals(".pdf", StringComparison.OrdinalIgnoreCase)
                    && (IsNamedAfterBook(path, bookFiles, comparer)
                        || comparer.Equals(
                            Path.GetFileNameWithoutExtension(path),
                            Path.GetFileName(Path.GetDirectoryName(path))));
        }

        /// <summary>Whether a file is an ebook or PDF, so that the folder's name says something about it.</summary>
        public static bool IsEbook(string path) =>
            EbookExtensions.Contains(Path.GetExtension(path)) && !IsSystemFile(path);

        /// <summary>
        /// Whether the files around a book include something that may be another book: untracked audio, an
        /// archive, or an ebook of another name. One ebook of another name is the book's own in a folder that
        /// is named for the book. A PDF says nothing either way, see <see cref="StaysBehind"/>.
        /// </summary>
        public static bool FolderHoldsOtherBooks(
            string folder,
            string? title,
            IEnumerable<string> untrackedFiles,
            IReadOnlyCollection<string> bookFiles,
            StringComparer comparer)
        {
            var untracked = untrackedFiles.ToList();
            if (untracked.Any(MayBeAnotherBook))
            {
                return true;
            }

            var ebooks = untracked.Where(path => IsEbook(path) && !IsPdf(path)).ToList();
            return ebooks.Any(path => !IsEbookOfBook(path, title, bookFiles, comparer))
                && !(IsNamedFor(folder, title) && CountNames(ebooks) == 1);
        }

        /// <summary>
        /// Whether a file stays where it is when the rest of a folder goes along with the book. PDFs often come
        /// with an audiobook under a name of their own, but in a folder with another name, such as the
        /// author's, one may just as well belong to another book.
        /// </summary>
        public static bool StaysBehind(
            string path,
            string folder,
            string? title,
            IReadOnlyCollection<string> bookFiles,
            StringComparer comparer) =>
            IsPdf(path)
            && !IsSystemFile(path)
            && !IsNamedFor(folder, title)
            && !IsEbookOfBook(path, title, bookFiles, comparer);

        private static bool IsPdf(string path) =>
            Path.GetExtension(path).Equals(".pdf", StringComparison.OrdinalIgnoreCase);

        private static int CountNames(IEnumerable<string> paths) =>
            paths.Select(path => FileUtils.NormalizeComparisonValue(Path.GetFileNameWithoutExtension(path)))
                .Distinct(StringComparer.Ordinal)
                .Count();

        private static bool IsEbookOfBook(
            string path,
            string? title,
            IReadOnlyCollection<string> bookFiles,
            StringComparer comparer)
        {
            var name = FileUtils.NormalizeComparisonValue(Path.GetFileNameWithoutExtension(path));
            return IsNamedAfterBook(path, bookFiles, comparer)
                || name.Length > 0
                    && (name == FileUtils.NormalizeComparisonValue(title)
                        || name == FileUtils.NormalizeComparisonValue(Path.GetFileName(Path.GetDirectoryName(path))));
        }

        /// <summary>
        /// Whether a folder is named for the book, as in "Dune" or "Frank Herbert - Dune (1965)". A folder
        /// that only has the title in its name, such as "Dune Saga", is not.
        /// </summary>
        private static bool IsNamedFor(string folder, string? title)
        {
            var words = FileUtils.NormalizeComparisonValue(title);
            if (words.Length == 0)
            {
                return false;
            }

            var name = Path.GetFileName(Path.TrimEndingDirectorySeparator(folder));
            var parts = Regex.Replace(name, @"\([^)]*\)|\[[^\]]*\]|\{[^}]*\}", " - ")
                .Split(" - ", StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
            return FileUtils.NormalizeComparisonValue(name) == words
                || Enumerable.Range(0, parts.Length).Any(first =>
                    Enumerable.Range(1, parts.Length - first).Any(count =>
                        FileUtils.NormalizeComparisonValue(string.Join(' ', parts.Skip(first).Take(count))) == words));
        }

        /// <summary>
        /// Whether a file is named after one of the book's own files in the same folder, such as
        /// "Title.jpg" or "Title.m4b.cue" beside "Title.m4b".
        /// </summary>
        public static bool IsNamedAfterBook(
            string path,
            IEnumerable<string> bookFiles,
            StringComparer comparer)
        {
            if (MayBeAnotherBook(path))
            {
                return false;
            }

            var folder = Path.GetDirectoryName(path);
            var stem = Path.GetFileNameWithoutExtension(path);
            return bookFiles.Any(bookFile =>
                comparer.Equals(Path.GetDirectoryName(bookFile), folder)
                && (comparer.Equals(Path.GetFileNameWithoutExtension(bookFile), stem)
                    || comparer.Equals(Path.GetFileName(bookFile), stem)));
        }

        /// <summary>
        /// Hidden files that systems and Listenarr itself leave behind, such as ".DS_Store" and "._Title.m4b".
        /// A title that merely begins with dots, such as "...And Ladies of the Club.m4b", is not one.
        /// </summary>
        private static bool IsSystemFile(string path)
        {
            var name = Path.GetFileName(path);
            if (!name.StartsWith('.'))
            {
                return false;
            }

            return name.StartsWith("._", StringComparison.Ordinal)
                || name.StartsWith(".listenarr-", StringComparison.Ordinal)
                || !Path.HasExtension(name.TrimStart('.'));
        }
    }
}
