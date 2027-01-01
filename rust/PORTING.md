# What the Rust version can do

The C# version on the branch `feature/sonarr-style-upgrades` stays the one to use until everything here is ticked.

The Rust version opens the same `config` folder: the same database, settings and sign-ins. What is ticked is compared
with answers that were recorded from the C# version (`reference/recorded`), field by field, on every push.

## Stages

1. **Reading** - sign-in, library, book, history, blocklist, wanted, status. This is where it is now. It writes nothing
   except who is signed in.
2. **Changing the library** - edit, monitor, delete, quality profiles, root folders, settings.
3. **Finding** - metadata, Add New, indexers, search, abook.link, NZBKing.
4. **Downloading** - SABnzbd, qBittorrent and the other clients, the queue, failed downloads.
5. **Files** - importing, upgrading, moving, scanning, the watched folders.
6. **The rest** - followed authors and series, calendar, notifications, Discord, Prowlarr, updating itself.
7. **Switching over** - both versions on a copy of the real library, then the Rust one takes the place of the C# one.

Two versions must never work on the same downloads and files at once. So stages 2 to 6 are tested on copies, and only
stage 7 touches the real library.

## Pages

- [x] Books: covers, filter, sort and search
- [ ] Books: overview and table views, view options, mass editor
- [x] Authors and series as lists
- [ ] Authors and series: their own pages, with following and searching
- [x] A book: details, files and history
- [ ] A book: every button (search, edit, move, rename, delete, monitor)
- [ ] Add New
- [ ] Library Import
- [ ] Calendar
- [ ] Queue
- [x] History: filter, search and pages
- [ ] History: try again, delete, sort by column
- [x] Blocklist: search and pages
- [ ] Blocklist: remove
- [x] Wanted: Missing and Cutoff Unmet, as lists
- [ ] Wanted: search and select
- [ ] Settings: Root Folders, Indexers, Clients, Quality Profiles, Notifications, Discord Bot, General
- [x] System: Status, with memory, database and version
- [ ] System: health messages, disk space and tasks
- [ ] System: Updates
- [x] System: About
- [ ] System: About, with the list of changes
- [ ] System: Log Files
- [x] Sign in and out
- [ ] Live changes without loading the page again (`/hubs/downloads`, `/hubs/logs`, `/hubs/settings`)

## Background jobs

- [ ] Searching for wanted books and better copies
- [ ] Looking up books on abook.link
- [ ] Adding new books of followed authors
- [ ] Adding new books of followed series
- [ ] Watching the download clients and the queue
- [ ] Downloading files directly
- [ ] Importing finished downloads
- [ ] Importing from the automatic import folder
- [ ] Watching the folder for failed books
- [ ] Cleaning up after moved downloads
- [ ] Forgetting old import jobs
- [ ] Moving books
- [ ] Scanning the library, and for files without a book
- [ ] Reading the details of files
- [ ] Getting FFmpeg
- [ ] Cleaning up old covers
- [ ] Updating itself

## Addresses

19 of 218. All start with `/api/v1`. Ticked ones answer like the C# version, apart from `/system/info`, which only has what
makes sense for this program, and `/images`, which only has the covers that are already there.

### abook.link

- [ ] `GET /abook-link`
- [ ] `PUT /abook-link/first`
- [ ] `POST /abook-link/next`
- [ ] `DELETE /abook-link/not-found`
- [ ] `GET /abook-link/not-found`
- [ ] `PUT /abook-link/nzbking`
- [ ] `POST /abook-link/nzbking/test`

### Account

- [ ] `GET /account/admins`
- [x] `POST /account/login`
- [x] `POST /account/logout`
- [x] `GET /account/me`

### Antiforgery

- [ ] `GET /antiforgery/token`

### API key

- [ ] `GET /configuration/apikey`
- [ ] `POST /configuration/apikey/generate-initial`
- [ ] `POST /configuration/apikey/regenerate`

### Automatic import folder

- [ ] `GET /auto-import-folder`
- [ ] `POST /auto-import-folder/choose`

### Blocklist

- [ ] `DELETE /blocklist`
- [x] `GET /blocklist`
- [ ] `DELETE /blocklist/audiobook/{audiobookId}`
- [x] `GET /blocklist/audiobook/{audiobookId}`
- [ ] `POST /blocklist/remove`
- [ ] `DELETE /blocklist/{id}`

### Book locks

- [ ] `DELETE /library/{id}/lock`
- [ ] `GET /library/{id}/lock`

### Diagnostics

- [ ] `POST /diagnostics/test-notification`

### Discord

- [ ] `GET /discord/bot-status`
- [ ] `GET /discord/diagnostics`
- [ ] `POST /discord/register-commands`
- [ ] `POST /discord/start-bot`
- [ ] `GET /discord/status`
- [ ] `POST /discord/stop-bot`

### Download clients

- [ ] `GET /download-clients`
- [ ] `POST /download-clients`
- [ ] `POST /download-clients/test`
- [ ] `DELETE /download-clients/{id}`
- [ ] `GET /download-clients/{id}`

### Downloading

- [ ] `GET /download/cached/{downloadId}/announces`
- [ ] `GET /download/cached/{downloadId}/torrent`
- [ ] `GET /download/processing/activity`
- [ ] `GET /download/processing/stats`
- [ ] `GET /download/queue`
- [ ] `DELETE /download/queue/{downloadId}`
- [ ] `POST /download/reprocess/all`
- [ ] `POST /download/reprocess/bulk`
- [ ] `POST /download/reprocess/{downloadId}`
- [ ] `POST /download/search-and-download`
- [ ] `POST /download/send`

### Downloads and the queue

- [ ] `GET /downloads`
- [ ] `GET /downloads/active`
- [ ] `DELETE /downloads/completed`
- [ ] `DELETE /downloads/failed`
- [ ] `DELETE /downloads/{id}`
- [ ] `GET /downloads/{id}`
- [ ] `POST /downloads/{id}/retry-import`

### FFmpeg

- [ ] `GET /ffmpeg/info`
- [ ] `POST /ffmpeg/scan`

### Folder picker

- [ ] `GET /filesystem/browse`
- [ ] `GET /filesystem/check-volume`
- [ ] `GET /filesystem/validate`

### Followed authors

- [ ] `POST /authors/monitoring`
- [ ] `GET /authors/monitoring/status`
- [ ] `DELETE /authors/monitoring/{id}`
- [ ] `PUT /authors/monitoring/{id}/quality-profile`

### Followed series

- [ ] `POST /series/monitoring`
- [ ] `GET /series/monitoring/status`
- [ ] `DELETE /series/monitoring/{id}`
- [ ] `PUT /series/monitoring/{id}/quality-profile`

### History

- [x] `GET /history`
- [x] `GET /history/audiobook/{audiobookId}`
- [ ] `DELETE /history/cleanup`
- [ ] `DELETE /history/clear`
- [x] `GET /history/indexers`
- [x] `GET /history/recent`
- [ ] `GET /history/source/{source}`
- [ ] `GET /history/type/{eventType}`
- [ ] `DELETE /history/{id}`
- [ ] `GET /history/{id}/details`

### Images

- [ ] `DELETE /images/{identifier}`
- [x] `GET /images/{identifier}`

### Indexers

- [ ] `GET /indexers`
- [ ] `POST /indexers`
- [ ] `GET /indexers/enabled`
- [ ] `POST /indexers/prowlarr/import`
- [ ] `POST /indexers/test`
- [ ] `DELETE /indexers/{id}`
- [ ] `GET /indexers/{id}`
- [ ] `PUT /indexers/{id}`
- [ ] `POST /indexers/{id}/debug-search`
- [ ] `POST /indexers/{id}/test`
- [ ] `PUT /indexers/{id}/toggle`

### Library

- [x] `GET /library`
- [ ] `POST /library/add`
- [ ] `POST /library/bulk-update`
- [ ] `GET /library/by-asin/{asin}`
- [ ] `GET /library/by-isbn/{isbn}`
- [ ] `POST /library/delete-bulk`
- [ ] `GET /library/move`
- [ ] `POST /library/move/requeue/{jobId}`
- [ ] `GET /library/move/{jobId}`
- [ ] `POST /library/preview-path`
- [ ] `POST /library/rename`
- [ ] `POST /library/rename/preview`
- [ ] `POST /library/scan/requeue/{jobId}`
- [ ] `GET /library/scan/{jobId}`
- [ ] `DELETE /library/{id}`
- [x] `GET /library/{id}`
- [ ] `PUT /library/{id}`
- [ ] `GET /library/{id}/delete-capabilities`
- [ ] `GET /library/{id}/files-debug`
- [x] `GET /library/{id}/identifiers`
- [ ] `PUT /library/{id}/identifiers`
- [ ] `POST /library/{id}/move`
- [ ] `GET /library/{id}/move/recovery`
- [ ] `POST /library/{id}/rename`
- [ ] `POST /library/{id}/rename/preview`
- [ ] `POST /library/{id}/rescan-metadata`
- [ ] `POST /library/{id}/scan`

### Manual import

- [ ] `POST /library/manual-import`
- [ ] `GET /library/manual-import/preview`

### Metadata

- [ ] `GET /metadata/asin-from-isbn/{isbn}`
- [ ] `GET /metadata/audible/{asin}`
- [ ] `GET /metadata/author`
- [ ] `GET /metadata/author/books`
- [ ] `POST /metadata/author/books/refresh`
- [ ] `POST /metadata/author/refresh`
- [ ] `GET /metadata/series`
- [ ] `GET /metadata/series/books`
- [ ] `POST /metadata/series/books/refresh`
- [ ] `POST /metadata/series/refresh`
- [ ] `GET /metadata/{asin}`

### Metadata sources

- [ ] `GET /configuration/apis`
- [ ] `POST /configuration/apis`
- [ ] `DELETE /configuration/apis/{id}`
- [ ] `GET /configuration/apis/{id}`

### Missing files on other storage

- [ ] `GET /library/{audiobookId}/weak-storage-missing-files`
- [ ] `POST /library/{audiobookId}/weak-storage-missing-files/confirm`

### Moving a root folder

- [ ] `GET /rootfolder-relocations/{id}`
- [ ] `POST /rootfolder-relocations/{id}/abandon-unpublished`
- [ ] `POST /rootfolder-relocations/{id}/retry`
- [ ] `GET /rootfolder-relocations/{id}/skipped/{audiobookId}`
- [ ] `DELETE /rootfolder-relocations/{id}/skipped/{audiobookId}/files/{audiobookFileId}`

### Notifications

- [ ] `POST /notifications/test`

### Program settings

- [x] `GET /configuration/bootstrap`
- [ ] `GET /configuration/startupconfig`
- [ ] `POST /configuration/startupconfig`

### Prowlarr

- [ ] `POST /prowlarr/debug/indexers/publish`
- [ ] `GET /prowlarr/debug/settings/clients`
- [ ] `POST /prowlarr/debug/test`
- [ ] `GET /prowlarr/indexer`
- [ ] `POST /prowlarr/indexer`
- [ ] `GET /prowlarr/indexer/info`
- [ ] `GET /prowlarr/indexer/schema`
- [ ] `GET /prowlarr/indexer/test`
- [ ] `POST /prowlarr/indexer/test`
- [ ] `DELETE /prowlarr/indexer/{id}`
- [ ] `GET /prowlarr/indexer/{id}`
- [ ] `PUT /prowlarr/indexer/{id}`
- [ ] `GET /prowlarr/indexers`
- [ ] `POST /prowlarr/indexers`
- [ ] `GET /prowlarr/indexers/schema`
- [ ] `GET /prowlarr/system/status`

### Quality profiles

- [x] `GET /qualityprofile`
- [ ] `POST /qualityprofile`
- [x] `GET /qualityprofile/default`
- [ ] `DELETE /qualityprofile/{id}`
- [x] `GET /qualityprofile/{id}`
- [ ] `PUT /qualityprofile/{id}`
- [ ] `POST /qualityprofile/{id}/score`

### Reading files again

- [ ] `POST /admin/reextract-file/{audiobookFileId}`
- [ ] `POST /admin/trigger-rescan`

### Remote path mappings

- [ ] `GET /remotepathmappings`
- [ ] `POST /remotepathmappings`
- [ ] `GET /remotepathmappings/client/{downloadClientId}`
- [ ] `POST /remotepathmappings/translate`
- [ ] `DELETE /remotepathmappings/{id}`
- [ ] `GET /remotepathmappings/{id}`
- [ ] `PUT /remotepathmappings/{id}`

### Root folders

- [ ] `GET /rootfolders`
- [ ] `POST /rootfolders`
- [ ] `GET /rootfolders/unmatched-results/{jobId}`
- [ ] `DELETE /rootfolders/{id}`
- [ ] `GET /rootfolders/{id}`
- [ ] `PATCH /rootfolders/{id}`
- [ ] `PUT /rootfolders/{id}`
- [ ] `POST /rootfolders/{id}/confirm-current-folder`
- [ ] `POST /rootfolders/{id}/path-changes`
- [ ] `POST /rootfolders/{id}/scan-unmatched`
- [ ] `GET /rootfolders/{id}/unmatched`
- [ ] `PATCH /rootfolders/{id}/weak-storage-policy`

### Search

- [ ] `GET /search`
- [ ] `POST /search`
- [ ] `GET /search/audible`
- [ ] `GET /search/audible/series`
- [ ] `GET /search/audible/series/books/{asin}`
- [ ] `GET /search/indexers`
- [ ] `GET /search/intelligent`
- [ ] `POST /search/test/{apiId}`
- [ ] `GET /search/title`
- [ ] `GET /search/{apiId}`

### Settings

- [ ] `GET /configuration/prowlarr-import`
- [ ] `GET /configuration/settings`
- [ ] `POST /configuration/settings`

### System

- [ ] `GET /system/health`
- [x] `GET /system/info`
- [ ] `GET /system/logs`
- [ ] `GET /system/logs/download`
- [ ] `POST /system/logs/test`
- [x] `GET /system/ready`
- [ ] `GET /system/storage`

### Unfinished imports

- [ ] `POST /file-registration-recovery/{operationId}/retry`

### Updates

- [ ] `GET /system/updates`
- [ ] `PUT /system/updates/automatic`
- [ ] `POST /system/updates/check`
- [ ] `POST /system/updates/install`

### Upgrades

- [ ] `GET /upgrades/settings`
- [ ] `PUT /upgrades/settings`

### Watched folder

- [ ] `GET /watched-folder`
