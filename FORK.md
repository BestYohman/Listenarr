# About this fork

This is an unofficial fork of [Listenarr](https://github.com/Listenarrs/Listenarr). It makes audiobook
upgrades behave the way they do in Sonarr and Radarr. Please report problems with it here, not to the
Listenarr project.

It is a test build. Back up your books, and try it on copies of a few of them before your real library.

[WHATS-NEW.md](WHATS-NEW.md) lists what changed in each release. The app shows it under System > About.

## Installing on Windows

1. Download `listenarr-upgrades-win-x64.zip` from the newest
   [release](https://github.com/BestYohman/Listenarr/releases).
2. Unzip it into a new folder and run `Listenarr.Api.exe`.
3. Open <http://localhost:4545>.

## Updating

Listenarr updates itself. Once a day it looks at
[this fork's releases](https://github.com/BestYohman/Listenarr/releases), and nowhere else. A new build is
downloaded, checked against its published checksum, and installed when no books are being moved or imported.
Listenarr then restarts by itself.

- **Settings > General > Updates** shows the running build. You can check or install there at once, and turn
  automatic updates off.
- Your `config` folder and any files of your own next to the program stay as they are.
- If the new build stops before it is ready, the old one is put back with the database as it was before the
  update. That build is not tried again by itself.
- The files of the build before stay in the `updates` folder next to the program. `updates/update.log` says
  what happened.
- Listenarr has to be allowed to write to its own folder, so do not keep it in `Program Files`.

### Updating by hand

Build 24 and earlier cannot update themselves, so this is needed once.

1. Close Listenarr.
2. Copy the `config` folder, next to `Listenarr.Api.exe`, somewhere safe.
3. Unzip the new version over the folder that holds `Listenarr.Api.exe`, and replace the files.
4. Start it again. The version is shown in the app as `upgrades.` and a number.

The first two test builds had a folder inside the zip. If you used one of those, unzip into the folder
where `Listenarr.Api.exe` is, not the one above it.

Only use zips from this fork's releases. The original project's downloads and its Docker images
(`ghcr.io/listenarrs/listenarr`, `therobbiedavis/listenarr`) do not have these changes. `UpdateMechanism` in
`config/config.json` does nothing.

### After updating from build 6 or earlier

- **Quality profiles:** open each one and choose **Sort by sound quality**, then save. Older profiles put
  every MP3 quality above or below every AAC quality, so a 64 kbps file could outrank a 128 kbps one.
- **Login:** an existing install keeps answering other devices, with or without a login. If you have none,
  turn one on, or see below to limit it to this PC.

## Opening it from other devices

Until you turn on a login, a new install only answers on the PC it runs on. Turn on the login in
Settings > General and other devices on your network can use it.

`AllowNetworkAccessWithoutLogin` in `config/config.json` controls this. Set it to `true` to allow other
devices with no login, which lets anyone on your network change or delete your books. Set it to `false`
to keep Listenarr to this PC. Restart Listenarr after changing it.

## What it adds

| Sonarr and Radarr | Here |
|---|---|
| Judge each release against the file on disk | Looks through all the results for the best quality that beats your copy, instead of giving up when the top result does not |
| Stop at the cutoff, or never upgrade | Both the scheduled search and the per-book Automatic Search respect the cutoff and the profile's upgrade switch |
| Do not fetch the same release twice | A release already tried for a book is skipped, and one whose files turn out to be at fault goes on the blocklist. A fault on your PC, such as a full or sleeping drive, never blocks a release |
| Quality comes from the release name | Audiobook listings often leave it out, so it is worked out from size and running time. A claim the size rules out is not believed |
| Recycling bin with cleanup days | Settings > General > Upgrades and Replaced Copies. One folder per drive is supported, and cleanup only deletes what Listenarr put there |
| Import a held download by hand | Activity > Import anyway, with the reason it was held. Retry import tries again without skipping the checks |

Scheduled upgrades also pause while 5 downloads are active, and the search for books you do not have yet
while 10 are. Downloads that are paused, in trouble or more than 2 days old do not count. You can change
both numbers in the same settings section.

### Which releases are taken for a book

Automatic searches only take a release that names the book and its author, and has nothing left over that could
make it another one:

- Notes such as "(Unabridged)" and ", Book 1" may be missing. "&" and "and", commas and accents make no difference.
- A full-cast or dramatized recording is only taken for a book that is one, and the other way round. GraphicAudio
  counts as dramatized.
- "Part 1" of a book is not the book.
- When the book and the listing both name narrators, one has to be the same.

Manual search shows everything that was found, as each indexer answers, with the releases named like the book
first. An indexer that could not be searched is listed with the reason.

### What is checked before a copy is replaced

The files themselves are checked, not the listing:

- The new files must rank above your best existing one, and the new copy must not sound worse overall.
  Codecs are compared fairly: 64 kbps AAC counts for more than 64 kbps MP3. An intro or credits track of
  another quality is ignored if it is under 2% of the running time.
- It may be at most 3 minutes shorter than your copy, or 15 minutes longer. Shorter books have smaller
  limits.
- No track may be missing from the numbering, when the files are numbered.
- The narrator must not be someone else, when both copies name one. If yours names none, the narrator
  listed for the book is used.

A copy that fails one of these waits in Activity with the reason, and your existing copy stays where it is.

If the PC or the app stops during a swap, it is finished or undone at the next start.

### Importing a library

Imported books are not monitored unless you choose it, because monitored books are searched for better
copies. Change **Monitor** on the import page if you want that.

Books that lie loose in one folder, such as an author's folder, can each be imported where they are.

### Importing a list of books

Library Import has a link to **Import a list of books**. It takes a CSV file with a Title and an Author
column, and finds each book at Audible. Series, Number and ASIN columns help when they are there.
With an ASIN the book is looked up directly, and taken if the author agrees; otherwise by title and author.

- A book is only taken by itself when title and author both agree. Of several recordings, the complete one
  is taken. For the others you choose, or search again under another name.
- The books are added without monitoring unless you choose it, so nothing is downloaded. No files are
  copied or moved.
- The list is kept in the browser. You can stop, close the page and go on later on the same computer.

### Which files go along with a book

Organize, Move, Import and Delete take a book's cover, notes and ebook along only when the folder holds
nothing that may be another book. Untracked audio and archives always count as that. An ebook of another
name counts too, unless it is the only one and the folder is named for the book, as in
`Frank Herbert - Dune (1965)`. A PDF of another name does not
count, but it stays behind unless the folder is named for the book. Then:

- Move and Import take only files with the same name as the book, such as `Title.jpg` beside `Title.m4b`.
- Organize leaves the others where they are.
- Delete removes only the book's own audio files.

Audio you did not choose is imported with a book only when its name is the same apart from part numbers.

An import with Move refuses a file that already belongs to another book in the library.

## When a book is locked

A move, organize or delete that was cut off is finished or undone by itself where that is safe. If it
still holds a book, the book's page says **This book is locked** and why, with an **Unlock this book** button.

Unlocking ends the unfinished job. The book keeps the files the library lists, and any of them that had
already been moved is put back. Copies stay on disk, and the page lists them in two groups: those checked
to be the same as the book's own files, which you can delete, and those to look at first. If a drive is
away, a book is only unlocked when all its listed files are there without it.

## Books from abook.link

Members of abook.link can add it in Settings > Indexers. Choose **abook.link** as the implementation and
enter an API key of the kind **Look up and unlock**, which you make on your Security page there, under API
keys. Use **Test** to check the key. Keys expire after a while; the list of indexers then says so.

- Automatic searches leave abook.link out. Instead Listenarr looks up one missing book at a time: a monitored book
  without files that the other indexers were asked for first, the newest first, and each at most once in 30 days. A
  search by hand includes abook.link.
- The books are 20 to 60 minutes apart, at other times every day, and none starts in the first 45 minutes to 3 hours
  after midnight, here or in UTC, when the sites start to count a new day. For one book there is a pause of up to 4
  minutes before each step: the page, the unlock, the search for the files and the download. By hand the pauses are 4 to
  12 seconds. Listenarr gives its own name with every request.
- **Get one book now** in the settings fetches the next book right away, within the same limits.
- Books can be put first with `PUT /api/v1/abook-link/first`, a list of `audiobookId` and `title`, the title as on the
  blocklist. Such a release comes off the blocklist when it is its turn, and is looked for on NZBKing before the others.
- Whatever the reason, Listenarr makes at most 10 requests in 5 minutes and 200 a day, and unlocks at most 25 books a
  day. What was used is kept in `config/abook-link.json`, so a restart does not start the count again.
- When the site asks to slow down, Listenarr waits as long as it says, and at least an hour. The second time within a day
  it turns the indexer off. So it does after 5 errors in a row, whether of abook.link or of the sites with the files, when
  the key is refused, and after 3 unlocked books in a row whose files were not found. The list of indexers says why. Only you can turn it on again.
- A book is unlocked when Listenarr is about to download it. That thanks the poster in your name.
- The search string is cleaned before it is used: `_ABOOK` at the end, and `abook.link - ` or `abook.ws-` in front, are
  not part of the names of the files.
- The files are looked up on NZBIndex, then Binsearch, then NZBKing, but NZBKing first for the books put first. The NZB
  goes to SABnzbd or NZBGet with its password.
- NZBKing needs your own free account: the key of its RSS feed for searching, and your name and password for the NZB.
  Enter them in Settings > Indexers > Books from abook.link. The key loses one search each time, and gets one back every
  hour. NZBKing deletes a key that runs out, so Listenarr searches at most 24 times a day. It gets at most 30 NZB files a
  day. When NZBKing shows a page that Listenarr does not know, such as a check for robots, it stops and tells you.
- A release whose files are nowhere, or are no longer complete, goes on the blocklist for that book, and on the list
  **Files not found** under the same setting, with the search string, what was searched for, the password and what each
  site answered. That list is encrypted on disk. The search string and password are never written to the log. When a
  site does not answer, nothing is blocked, and the release is not unlocked a second time.
- The site shows the size and length of a book only for some releases. Those can be compared with the copy
  you have. The others have an unknown quality, so they are not used as upgrades.

## History

The **History** page, under Activity in the menu, lists what happened to your books: grabbed, imported,
upgraded, failed, deleted and renamed, newest first. Each grab shows the indexer it came from, its quality
and size, and **Details** shows the download client and any error. You can filter by kind of event, by
indexer, and by the title of the book or release. **Every event** also shows the steps in between, such as
each copied file.

## Whole series

- When you add a book that is part of a series, the **Series** field offers the whole series too: only the
  books that exist now, or also new ones as they appear.
- The page of a series or an author has a **Monitor** button in its header. It adds the books you do not
  have as wanted books, and checks once a day for new ones. It uses the language and region of
  Settings > General, and the default folder.
- Audible often sells one recording twice, once for the US and once for the UK. Such a pair is shown and
  added as one book. Other narrators and abridged versions are different recordings and stay.

## Known limits

- A book that you delete comes back with the next daily check while its series or author is monitored.
  Turn off monitoring for that book instead of deleting it.
- An organize that is cut off at the wrong moment can leave old files beside the renamed ones. A later scan
  may then list them as extra chapters.
- When loose books that share a folder are moved with a whole library, files that do not have a book's own
  name, such as `cover.jpg`, stay in the old folder.
- A whole library cannot be moved while a file it lists is missing on disk. Rescan that book first.
- A book that is stuck in an unfinished move of a whole library is not unlocked from its page. Retry the
  library move in Settings > Root Folders.
- The first copy of a book fetched from Usenet is still chosen by score, as in Listenarr, not by quality.
- If the best release cannot be sent to the download client, the next search tries the same one again.
- A download that was skipped stays in the download client until you remove it in Activity.
- A finished Usenet download is only deleted from the download folder when its folder is named after it and
  holds nothing that was not imported. Otherwise it is kept, and the log says why.
- With no login and a reverse proxy on the same PC that does not pass on the visitor's address, every
  visitor looks like this PC. Turn on the login before you use a proxy.
- Removing a held download in Activity also forgets that it was tried, so a later search can fetch it again.
- Logs written by earlier versions may hold indexer keys. Delete the old files in `config/logs` before
  you share that folder.

## What it includes from Listenarr's open pull requests

- [#752](https://github.com/Listenarrs/Listenarr/pull/752): swaps in a better copy safely and puts the
  old one back if anything fails.
- [#1023](https://github.com/Listenarrs/Listenarr/pull/1023): quality profile fixes.

## Going back to the official version

Put back the `config` folder you copied before installing this build. The quality profile change from
#1023 adds a database column that the official version does not expect.

Recycle bin settings are in `config/upgrades.json`, which the official version ignores.

## Updating the code from upstream

```
git fetch upstream
git merge upstream/canary
```

Every published build is installed by the copies that update themselves. A build is published when the first
line of a commit message contains `[release]` and all its tests pass, including a real update on Windows. What was
added to [WHATS-NEW.md](WHATS-NEW.md) since the release before it becomes the release notes.

Do not use GitHub's **Sync fork** button on this branch. It brings in the original project's changes untested, and when
they clash with the ones here it offers to discard this fork's commits.

If upstream ever adds an updater of its own, the test `ForkUpdateSourceTests` fails after the merge. Remove
that feature before you publish a build, because it would put the original version over this one.

When #752 or #1023 is merged upstream, take upstream's version of any conflict in those files first. If
#1023 gets a new migration id, a database that already has its column is recognised at startup.

## Sonarr's look

The whole app wears Sonarr and Radarr's dark theme: their colours, the Roboto font, a search line beside the logo,
a sidebar whose sections open to show their pages (Library Import and Add New under Audiobooks, History under
Activity, Log Files under System), page toolbars with a label under each icon, and Sonarr's buttons, fields,
tables, cards and pop-ups. It lives in `fe/src/styles/theme/sonarr.css`, loaded after everything else; each rule
starts with `html:not(#_)` so it wins over the styles a page keeps for itself.

## Downloads

- A torrent is copied, not moved. As soon as the import is recorded and every file of the book is in the library,
  "remove and delete" removes the torrent with its files, even while it is still seeding. Torrents Listenarr did
  not add are never touched, so private-tracker torrents keep seeding.
- A failed SABnzbd job shows SABnzbd's own reason, such as missing articles.
- An indexer that answers "slow down" (429) is left alone for 15 minutes, longer each time it asks again (up to
  3 hours, or as long as it asked), and the clock resets once it answers normally.
- A question mark with a space on each side of it in a release name is read as the dash it once was.
- A torrent that is getting no data (no one sharing it, or still waiting for its details) does not count towards
  the limit of active downloads once it is 30 minutes old, so dead torrents cannot stop the searches. One that has
  received nothing at all in 6 hours fails: its release is blocklisted, it is removed from qBittorrent, and the
  next search looks for another release. A torrent stuck partway with no seeders connected and no new data fails
  the same way after 24 hours; new data starts its clock again. Both times are set under Settings → Clients →
  Stalled Torrents (0 never gives up), and are kept in `config/upgrades.json`. What a failed torrent downloaded
  stays in the client's download folder.
- **Quality profile changes count at once.** Each book and its profile are read again when its turn comes in an
  automatic search pass, so a change made while a pass runs no longer throws away what the rest of it finds. Saving a
  profile makes all its books due for a search again. Books never searched come first, then those waiting longest.
- **Failed downloads live in History.** As in Sonarr, a failed download leaves Activity → Queue once it has been
  handled. The queue still shows it when failed download handling is off, and for direct downloads, whose failures
  History does not record. Grabs and failures are now linked to their book, so the book's own History tab lists them.
- **Automatic import folder.** Settings → Clients → Automatic Import Folder names a folder whose books are taken in
  whole: put a folder, or a single file, in it and Listenarr finds the book at Audible, adds it to the library
  (unmonitored) and runs the normal import. It is checked every minute, and a book counts as complete when nothing
  about it has changed for 2 minutes and no program has its files open. The title and author from the names, the
  folders around it (Author/Title, Author/Series/Title) or the tags must both agree with Audible's, and the length
  must be within 80 to 125 percent of Audible's, so that half a book is not taken for the whole. Of several
  recordings the one of the same length is taken. When it is not sure, the settings page lists the book with a "Choose
  the book" button. A book already in the library without files gets them; one that has files is left alone. New books
  go to the default library folder or the one chosen there. Originals are deleted once imported, under the same checks
  as for the watched folder; that can be turned off. It must be apart from the library and the watched folder.
- **Watched folder.** Settings → Clients → Watched Downloads Folder names a folder where books downloaded by hand arrive. It is
  checked every 2 minutes. A folder with audio in it counts as one book (CD1, Disc 2 and the like belong to the folder
  above them). Once nothing in it has changed for 4 minutes, its name, the audio files' name, the name of the folder
  around it and last the file's tags are compared with the monitored books that have no files, with the same title and
  author check as an automatic search. If exactly one book fits, the folder goes through the normal import, with the
  usual move or copy setting. Everything else is left alone, listed under the setting with the reason, and tried again
  every 30 minutes. SABnzbd's unfinished folders and loose files are ignored. The folder cannot be a whole drive or
  overlap the library. With "Delete downloads after import" on (off by default), an imported download is deleted from
  the folder, permanently, once every audio file in it has a copy of the same size among the book's files on disk. It
  is kept, with the reason shown, when it holds anything else than audio and a release's usual small files (.nfo,
  .sfv, .par2, covers). The folder around it goes too when only such small files are left in it.
- Each grab's History entry keeps the release's indexer, quality and size, so History still shows them (and the
  indexer filter still finds the grab) after the finished download has been cleaned up. Grabs from before build 65
  did not keep them.

## Review fixes (Dec 20)

From an outside review, checked against the code before changing anything:

- The download monitor keeps running if the database is busy when it starts.
- Paths on a network share (`\\server\share\...`) keep the separator after the share name.
- A torrent's 6-hour clock starts when it is first seen stalled with nothing received, not when it was grabbed,
  so time waiting in qBittorrent's queue does not count.
- Removing a torrent with its files needs to know where the client keeps it; without that, the files stay.
- After a failed manual removal, Listenarr checks for the client's own ID, not its own.
- Testing a download client sends saved credentials only to the address they were saved for.
- Private addresses written for IPv6 (`::ffff:192.168.x.x`), `0.0.0.0/8`, `::` and `100.64.0.0/10` count as
  internal for outgoing requests.
- The session's last-used time is written at most every 5 minutes, not on every request.
- Failure handling goes on if History cannot be written, and logs a failed removal from the client.
- abook.link's "slow down" and unlock limit rest the indexer; a short outage pause never shortens a longer one.
- A book title starting with "..." is not mistaken for a path leaving its folder; `D:\Books` no longer matches
  `D:\Books2`.
- Signing in starts live updates without a page refresh; keepalives resume when the tab is shown again.
- Deleting a webhook works; the header theme no longer restyles the book and series pages' own bars; the gap
  under the Settings toolbar is gone; three missing icon/loading imports were added.

## More of Sonarr's layout

- **Activity → Blocklist:** every blocked release, newest first, with its book, reason, size and date; search,
  select, Remove Selected, remove one, or Clear all. (`GET /blocklist`, `POST /blocklist/remove`,
  `DELETE /blocklist`; the release identifier is not returned, since a torrent's can carry a passkey.)
- **Wanted → Missing / Cutoff Unmet:** Cutoff Unmet lists monitored books whose files are below their profile's
  cutoff. Rows can be selected for Search Selected or Unmonitor Selected.
- **History:** Event and Date columns sort; each event has Sonarr's coloured icon.
- **Library:** a View menu (Posters, Overview with the book's summary, Table without covers and with a Series
  column), an Options menu (show details, poster size), a Mass Editor footer while books are selected, and the
  footer shows how many books are shown, monitored and missing.
- **Book page:** the action bar is Sonarr's toolbar on desktop, each action with its name under the icon, and it
  gains **Automatic Search** (search every indexer and grab the best release). A bookmark beside the title
  monitors or unmonitors the book.
- **Author and series pages:** **Search Missing** searches every monitored book there that has no files.
- **Settings:** forms put the label on the left and the field and help on the right; indexer, download client,
  webhook and quality profile grids end with a "+" card.
- **System → Updates:** the updates section, also still under Settings → General. The Download Clients health
  card links to their settings.
