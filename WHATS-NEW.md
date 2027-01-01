# What's new

This is an unofficial version of [Listenarr](https://github.com/Listenarrs/Listenarr), made from version 1.11.5. The Listenarr project does not make or support it. [FORK.md](FORK.md) explains how to install it and how everything works.

## What this version adds

- **Upgrades like Sonarr and Radarr.** A book is replaced with a better copy until it is as good as your quality profile asks for. The old copy goes to a recycling bin.
- **Careful downloads.** Listenarr checks that a release is the right book before it takes it, and again before anything in your library is replaced. Releases that turn out to be bad go on a blocklist.
- **The look of Sonarr and Radarr.** The same colours, menus and toolbars, with pages for History, Blocklist, Wanted and Cutoff Unmet.
- **Whole series.** See every book of a series once, and add or monitor the series in one go.
- **Lists of books.** Import books from a CSV file.
- **Folders that import by themselves.** One for books you download by hand, and one where you drop any book to have it added and organized.
- **Books from abook.link.** Found slowly and within strict limits, and downloaded with SABnzbd or NZBGet.
- **Updates by itself.** New builds come from this version's own releases, never from the original project's.

## January 1, 2027

- New: an About page under System with this list. Every release on GitHub now says what changed too.
- Fixed: a release that holds the same files as the copy you have is no longer downloaded as an upgrade.
- NZBKing is searched at most 24 times a day, so that your key can never run out.

## December 31, 2026

- New: books from abook.link are looked up one at a time, at random times and with pauses between the steps. There are limits for each day and for each five minutes, and Listenarr stops by itself when the site asks it to slow down.
- New: NZBKing as a place to find the files, with your own free account.
- New: "Get one book now", the latest results, and a list of files that were not found, all under Settings > Indexers.
- Fixed: searches for the files of abook.link books included marks that are not part of the file names.
- Fixed: a finished SABnzbd or NZBGet download that unpacked several folders deep was left behind after the import.

## December 30, 2026

- New: the automatic import folder. Drop a book in, and Listenarr finds out which one it is, adds it and puts it in your library. When it is not sure, it asks you to choose.
- Both import folders are picked in Settings, with a Browse button.

## December 28, 2026

- New: the watched folder. Books you download by hand are imported when they match a book you are missing, and can be deleted from the folder afterwards.

## December 25, 2026

- Searches use the quality profile as it is now, and saving a profile searches for its books again.
- Failed downloads are shown in History only, with a link to their book.
- Fixed: the uptime started again with every look at the System page.

## December 21, 2026

- Torrents that stop partway are given up on, and another release is tried. You set how long to wait in Settings > Clients.
- When a copy is held back because of its narrator, both narrators are named.

## December 20, 2026

- New: a Blocklist page, and Wanted pages for Missing and Cutoff Unmet where you can select several books.
- New: an Automatic Search button on each book, and Search Missing for authors and series.
- New: a Mass Editor, more library views, and sorting in History.
- Fixed: many problems found in two reviews of the code, among them safer handling of passwords, folders and removed downloads.

## December 18, 2026

- New: the look of Sonarr and Radarr.
- New: a History page that shows where every download came from.
- Finished torrents are removed with their files as soon as the book is in your library.
- Torrents nobody shares are given up on after a while, and no longer hold up other searches.
- Indexers that ask to slow down are left alone for as long as they say.
- SABnzbd's own reason is shown when a download fails.
- Fixed: some books on network shares could not be imported.

## December 17, 2026

- New: abook.link as an indexer.
- New: import a list of books from a CSV file, with or without their ASIN.
- New: add a whole series at once, with each book shown only once.
- Manual search shows results as they come in, and what went wrong with each indexer.
- Better matching of titles, editions and unabridged books, so fewer wrong downloads.
- Fixed: books were imported before SABnzbd had finished unpacking them.

## December 16, 2026

- New: Listenarr updates itself, and puts the old build back when the new one does not start.
- Fixed: a path mapping could not always be saved.

## December 15, 2026

- The first build, with upgrades, the recycling bin and the checks before a copy is replaced.
- Move, Organize, Import and Delete keep their hands off the files of other books, and can be finished after an interruption.
