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

        /// <summary>
        /// Whether the files around a book include something that may be another book: untracked audio, an
        /// archive, or, in a folder that does not carry the book's title, an ebook of another name.
        /// </summary>
        public static bool FolderHoldsOtherBooks(
            string folder,
            string? title,
            IEnumerable<string> untrackedFiles,
            IReadOnlyCollection<string> bookFiles,
            StringComparer comparer)
        {
            var folderIsTheBooks = CarriesTitle(folder, title);
            return untrackedFiles.Any(path => MayBeAnotherBook(path)
                || !folderIsTheBooks
                    && EbookExtensions.Contains(Path.GetExtension(path))
                    && !IsSystemFile(path)
                    && !IsNamedAfterBook(path, bookFiles, comparer));
        }

        /// <summary>Whether a folder is named for the book, as in "Dune" or "Frank Herbert - Dune (1965)".</summary>
        private static bool CarriesTitle(string folder, string? title)
        {
            var words = FileUtils.NormalizeComparisonValue(title);
            return words.Length > 0
                && $" {FileUtils.NormalizeComparisonValue(Path.GetFileName(Path.TrimEndingDirectorySeparator(folder)))} "
                    .Contains($" {words} ", StringComparison.Ordinal);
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
