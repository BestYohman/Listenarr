#!/usr/bin/env bash
# Writes the notes of a release: what was added to WHATS-NEW.md since the release before it.
# Usage: release-notes.sh <build> <commit message>
set -euo pipefail
build="$1"
message="$2"
pages="https://github.com/${GITHUB_REPOSITORY:-BestYohman/Listenarr}/blob/upgrades-$build"

last="$(git tag --list 'upgrades-*' --merged HEAD | sort -t- -k2 -n | tail -n 1)"
added=""
if [ -n "$last" ]; then
  added="$(git diff --unified=0 "$last" HEAD -- WHATS-NEW.md | sed -n '/^+++/d; s/^+//p')"
fi

if ! grep -q '^- ' <<< "$added"; then
  # Nothing for users, so the first line of the commit has to do.
  added="- $(head -n 1 <<< "$message" | sed 's/ *\[release\]//')"
fi

# A link to a file only works inside the repository.
sed "1{/^# /d}; s|](\([A-Z-]*\.md\))|]($pages/\1)|g" <<< "$added"
cat <<END

---
**Windows:** download \`listenarr-upgrades-win-x64.zip\`. A copy that is already installed updates itself. [How to install it]($pages/FORK.md#installing-on-windows) and [everything that changed]($pages/WHATS-NEW.md).
END
