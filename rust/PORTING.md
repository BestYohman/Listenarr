# What the Rust version can do

It does everything the C# version does for you: finding, downloading, importing, upgrading and following, with the same
pages. It opens the same `config` folder: the same database, settings and sign-ins. Nothing in the database has a new form,
so the C# version can still be started again afterwards.

How that was checked:

- Answers that were recorded from the C# version for a made-up library (`reference/recorded`) are compared field by field
  on every push.
- Whole ways are run against pretend shops, indexers and download programs (`src/tests/flows.rs`): adding, downloading,
  importing, upgrading, failing, blocking, sharing torrents, abook.link and its limits, NZBKing, the watched folders,
  moving, and going on after a power cut.
- On Windows, an older build updates itself to the new one, and comes back from one that does not start.

What only ever ran against pretend servers until somebody uses it for real: MyAnonamouse, NZBGet, Transmission, Deluge,
Discord, and the services for notifications.

**Only one of the two versions may run on a library.** To look at it beside the C# version, start it with `--look`, which
changes nothing.

## What is different on purpose

- Audible, Audnexus and MyAnonamouse are asked under Listenarr's own name.
- The details of sound files are read by the program itself. FFmpeg is not needed, and not downloaded.
- RAR and 7z archives are opened with the `tar` of Windows. ZIP needs nothing.
- The daily look through the library reports missing files under System, Status, and never forgets them by itself. "Refresh"
  on the book does.
- Moves and imports are written down before they begin, and put right at the next start. So there are no jobs to recover by
  hand, and the addresses for that are gone.
- The pages are made by the program. So the addresses that only the old pages used are gone too, and so are the live
  connections under `/hubs`; `/live` takes their place.

## Addresses

For other programs, such as Prowlarr. 157 of 218 are here, all under `/api/v1`. The others were for the old pages, for searching for
faults, or for jobs that no longer exist. `/system/info` only has what makes sense for this program.

### abook.link

- [x] `GET /abook-link`
- [x] `PUT /abook-link/first`
- [x] `POST /abook-link/next`
- [x] `DELETE /abook-link/not-found`
- [x] `GET /abook-link/not-found`
- [x] `PUT /abook-link/nzbking`
- [x] `POST /abook-link/nzbking/test`

### Account

- [x] `GET /account/admins`
- [x] `POST /account/login`
- [x] `POST /account/logout`
- [x] `GET /account/me`

### Antiforgery

- [x] `GET /antiforgery/token`

### API key

- [ ] `GET /configuration/apikey`
- [x] `POST /configuration/apikey/generate-initial`
- [x] `POST /configuration/apikey/regenerate`

### Automatic import folder

- [ ] `GET /auto-import-folder`
- [ ] `POST /auto-import-folder/choose`

### Blocklist

- [x] `DELETE /blocklist`
- [x] `GET /blocklist`
- [x] `DELETE /blocklist/audiobook/{audiobookId}`
- [x] `GET /blocklist/audiobook/{audiobookId}`
- [x] `POST /blocklist/remove`
- [x] `DELETE /blocklist/{id}`

### Book locks

- [ ] `DELETE /library/{id}/lock`
- [ ] `GET /library/{id}/lock`

### Diagnostics

- [x] `POST /diagnostics/test-notification`

### Discord

- [x] `GET /discord/bot-status`
- [ ] `GET /discord/diagnostics`
- [ ] `POST /discord/register-commands`
- [x] `POST /discord/start-bot`
- [ ] `GET /discord/status`
- [x] `POST /discord/stop-bot`

### Download clients

- [x] `GET /download-clients`
- [x] `POST /download-clients`
- [x] `POST /download-clients/test`
- [x] `DELETE /download-clients/{id}`
- [x] `GET /download-clients/{id}`

### Downloading

- [ ] `GET /download/cached/{downloadId}/announces`
- [ ] `GET /download/cached/{downloadId}/torrent`
- [ ] `GET /download/processing/activity`
- [ ] `GET /download/processing/stats`
- [x] `GET /download/queue`
- [x] `DELETE /download/queue/{downloadId}`
- [ ] `POST /download/reprocess/all`
- [ ] `POST /download/reprocess/bulk`
- [x] `POST /download/reprocess/{downloadId}`
- [x] `POST /download/search-and-download`
- [x] `POST /download/send`

### Downloads and the queue

- [x] `GET /downloads`
- [x] `GET /downloads/active`
- [x] `DELETE /downloads/completed`
- [x] `DELETE /downloads/failed`
- [x] `DELETE /downloads/{id}`
- [x] `GET /downloads/{id}`
- [x] `POST /downloads/{id}/retry-import`

### FFmpeg

- [ ] `GET /ffmpeg/info`
- [ ] `POST /ffmpeg/scan`

### Folder picker

- [x] `GET /filesystem/browse`
- [ ] `GET /filesystem/check-volume`
- [x] `GET /filesystem/validate`

### Followed authors

- [x] `POST /authors/monitoring`
- [x] `GET /authors/monitoring/status`
- [x] `DELETE /authors/monitoring/{id}`
- [x] `PUT /authors/monitoring/{id}/quality-profile`

### Followed series

- [x] `POST /series/monitoring`
- [x] `GET /series/monitoring/status`
- [x] `DELETE /series/monitoring/{id}`
- [x] `PUT /series/monitoring/{id}/quality-profile`

### History

- [x] `GET /history`
- [x] `GET /history/audiobook/{audiobookId}`
- [x] `DELETE /history/cleanup`
- [x] `DELETE /history/clear`
- [x] `GET /history/indexers`
- [x] `GET /history/recent`
- [x] `GET /history/source/{source}`
- [x] `GET /history/type/{eventType}`
- [x] `DELETE /history/{id}`
- [x] `GET /history/{id}/details`

### Images

- [x] `DELETE /images/{identifier}`
- [x] `GET /images/{identifier}`

### Indexers

- [x] `GET /indexers`
- [x] `POST /indexers`
- [x] `GET /indexers/enabled`
- [x] `POST /indexers/prowlarr/import`
- [x] `POST /indexers/test`
- [x] `DELETE /indexers/{id}`
- [x] `GET /indexers/{id}`
- [x] `PUT /indexers/{id}`
- [ ] `POST /indexers/{id}/debug-search`
- [x] `POST /indexers/{id}/test`
- [x] `PUT /indexers/{id}/toggle`

### Library

- [x] `GET /library`
- [x] `POST /library/add`
- [x] `POST /library/bulk-update`
- [x] `GET /library/by-asin/{asin}`
- [x] `GET /library/by-isbn/{isbn}`
- [x] `POST /library/delete-bulk`
- [ ] `GET /library/move`
- [ ] `POST /library/move/requeue/{jobId}`
- [ ] `GET /library/move/{jobId}`
- [x] `POST /library/preview-path`
- [ ] `POST /library/rename`
- [ ] `POST /library/rename/preview`
- [ ] `POST /library/scan/requeue/{jobId}`
- [ ] `GET /library/scan/{jobId}`
- [x] `DELETE /library/{id}`
- [x] `GET /library/{id}`
- [x] `PUT /library/{id}`
- [ ] `GET /library/{id}/delete-capabilities`
- [ ] `GET /library/{id}/files-debug`
- [x] `GET /library/{id}/identifiers`
- [x] `PUT /library/{id}/identifiers`
- [ ] `POST /library/{id}/move`
- [ ] `GET /library/{id}/move/recovery`
- [x] `POST /library/{id}/rename`
- [x] `POST /library/{id}/rename/preview`
- [x] `POST /library/{id}/rescan-metadata`
- [x] `POST /library/{id}/scan`

### Manual import

- [ ] `POST /library/manual-import`
- [ ] `GET /library/manual-import/preview`

### Metadata

- [x] `GET /metadata/asin-from-isbn/{isbn}`
- [x] `GET /metadata/audible/{asin}`
- [x] `GET /metadata/author`
- [x] `GET /metadata/author/books`
- [x] `POST /metadata/author/books/refresh`
- [x] `POST /metadata/author/refresh`
- [x] `GET /metadata/series`
- [x] `GET /metadata/series/books`
- [x] `POST /metadata/series/books/refresh`
- [x] `POST /metadata/series/refresh`
- [x] `GET /metadata/{asin}`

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

- [x] `POST /notifications/test`

### Program settings

- [x] `GET /configuration/bootstrap`
- [x] `GET /configuration/startupconfig`
- [x] `POST /configuration/startupconfig`

### Prowlarr

- [ ] `POST /prowlarr/debug/indexers/publish`
- [ ] `GET /prowlarr/debug/settings/clients`
- [ ] `POST /prowlarr/debug/test`
- [x] `GET /prowlarr/indexer`
- [x] `POST /prowlarr/indexer`
- [x] `GET /prowlarr/indexer/info`
- [x] `GET /prowlarr/indexer/schema`
- [x] `GET /prowlarr/indexer/test`
- [x] `POST /prowlarr/indexer/test`
- [x] `DELETE /prowlarr/indexer/{id}`
- [x] `GET /prowlarr/indexer/{id}`
- [x] `PUT /prowlarr/indexer/{id}`
- [x] `GET /prowlarr/indexers`
- [x] `POST /prowlarr/indexers`
- [x] `GET /prowlarr/indexers/schema`
- [x] `GET /prowlarr/system/status`

### Quality profiles

- [x] `GET /qualityprofile`
- [x] `POST /qualityprofile`
- [x] `GET /qualityprofile/default`
- [x] `DELETE /qualityprofile/{id}`
- [x] `GET /qualityprofile/{id}`
- [x] `PUT /qualityprofile/{id}`
- [ ] `POST /qualityprofile/{id}/score`

### Reading files again

- [ ] `POST /admin/reextract-file/{audiobookFileId}`
- [ ] `POST /admin/trigger-rescan`

### Remote path mappings

- [x] `GET /remotepathmappings`
- [x] `POST /remotepathmappings`
- [x] `GET /remotepathmappings/client/{downloadClientId}`
- [x] `POST /remotepathmappings/translate`
- [x] `DELETE /remotepathmappings/{id}`
- [x] `GET /remotepathmappings/{id}`
- [x] `PUT /remotepathmappings/{id}`

### Root folders

- [x] `GET /rootfolders`
- [x] `POST /rootfolders`
- [ ] `GET /rootfolders/unmatched-results/{jobId}`
- [x] `DELETE /rootfolders/{id}`
- [x] `GET /rootfolders/{id}`
- [x] `PATCH /rootfolders/{id}`
- [x] `PUT /rootfolders/{id}`
- [ ] `POST /rootfolders/{id}/confirm-current-folder`
- [ ] `POST /rootfolders/{id}/path-changes`
- [ ] `POST /rootfolders/{id}/scan-unmatched`
- [ ] `GET /rootfolders/{id}/unmatched`
- [ ] `PATCH /rootfolders/{id}/weak-storage-policy`

### Search

- [ ] `GET /search`
- [ ] `POST /search`
- [x] `GET /search/audible`
- [x] `GET /search/audible/series`
- [x] `GET /search/audible/series/books/{asin}`
- [x] `GET /search/indexers`
- [x] `GET /search/intelligent`
- [ ] `POST /search/test/{apiId}`
- [x] `GET /search/title`
- [ ] `GET /search/{apiId}`

### Settings

- [x] `GET /configuration/prowlarr-import`
- [x] `GET /configuration/settings`
- [x] `POST /configuration/settings`

### System

- [x] `GET /system/health`
- [x] `GET /system/info`
- [x] `GET /system/logs`
- [x] `GET /system/logs/download`
- [ ] `POST /system/logs/test`
- [x] `GET /system/ready`
- [x] `GET /system/storage`

### Unfinished imports

- [ ] `POST /file-registration-recovery/{operationId}/retry`

### Updates

- [x] `GET /system/updates`
- [x] `PUT /system/updates/automatic`
- [x] `POST /system/updates/check`
- [x] `POST /system/updates/install`

### Upgrades

- [x] `GET /upgrades/settings`
- [x] `PUT /upgrades/settings`

### Watched folder

- [ ] `GET /watched-folder`
