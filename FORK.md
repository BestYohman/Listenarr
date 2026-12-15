# About this fork

This is an unofficial fork of [Listenarr](https://github.com/Listenarrs/Listenarr). It makes audiobook
upgrades behave the way they do in Sonarr and Radarr. Please report problems with it here, not to the
Listenarr project.

## What it includes from Listenarr's open pull requests

- [#752](https://github.com/Listenarrs/Listenarr/pull/752): swaps in a better copy safely and puts the
  old one back if anything fails.
- [#1023](https://github.com/Listenarrs/Listenarr/pull/1023): quality profile fixes.

## What it adds

| Sonarr and Radarr | Here |
|---|---|
| Judge each release against the file on disk | Looks through all the results for the best quality that beats your copy, instead of giving up when the top result does not |
| Stop at the cutoff | The per-book Automatic Search button now respects the cutoff too, not only the scheduled search |
| Do not fetch the same release twice | A release already tried for a book is skipped, and one whose files turn out not to be better goes on the blocklist |
| Quality comes from the release name | Audiobook listings often leave it out, so it is worked out from size and running time. A claim the size rules out is not believed |
| Recycling bin with cleanup days | Settings > General > Replaced Copies. One folder per drive is supported, and cleanup only deletes what Listenarr put there |
| Import a held download by hand | Activity > Import anyway, with the reason it was held |

Before replacing anything, the real files are checked: every new file must beat your best existing one,
and the running time must match (up to 1% shorter or 3% longer, with a small minimum allowance).

## Going back to the official version

Recycle bin settings are in `config/upgrades.json`, not the database. The quality profile change from
#1023 does add a database column, so back up the `config` folder before installing this build and
restore it if you go back.

## Updating from upstream

```
git fetch upstream
git merge upstream/canary
```

When #752 or #1023 is merged upstream, take upstream's version of any conflict in those files first.
