#!/usr/bin/env bash
# Starts the C# version on libraries that the Rust version worked on, and compares what both say about them.
# So somebody who tried the Rust version can go back.
# Usage: back.sh <folder of the C# program> <Rust program> <folder of a library>...
set -uo pipefail
app="$1"; rust="$2"; shift 2
export TZ=UTC ASPNETCORE_URLS=http://127.0.0.1:4545 DOTNET_gcServer=0
failed=0

wait_for() {
  for _ in $(seq 60); do
    curl -fsS "$1/api/v1/system/ready" > /dev/null 2>&1 && return 0
    kill -0 "$pid" 2> /dev/null || return 1
    sleep 1
  done
  return 1
}
get() { curl -sS "$1/api/v1/$2" | python3 -m json.tool --sort-keys --no-ensure-ascii; }

for root in "$@"; do
  echo "== $root"
  answers="$(mktemp -d)"; export LISTENARR_CONTENT_ROOT="$root"
  # Its jobs would ask the real sites, so they only run where there is nothing to ask.
  asks="$(sqlite3 "$root/config/database/listenarr.db" "SELECT count(*) FROM Indexers WHERE Implementation = 'AbookLink'")"
  if [ "$asks" = 0 ]; then unset LISTENARR_DISABLE_HOSTED_SERVICES; else export LISTENARR_DISABLE_HOSTED_SERVICES=true; fi
  (cd "$app" && exec dotnet Listenarr.Api.dll) > "$answers/start.log" 2>&1 & pid=$!
  if ! wait_for http://127.0.0.1:4545; then
    echo "::error::The C# version did not start on $root"; tail -20 "$answers/start.log"; failed=1; kill "$pid"; continue
  fi
  sleep 5
  mkdir "$answers/old" "$answers/new"
  list="library history blocklist downloads rootfolders qualityprofile"
  for what in $list; do get http://127.0.0.1:4545 "$what" > "$answers/old/$what.json"; done
  # Something that only works when it accepts the files and folders in the database.
  for id in $(sqlite3 "$root/config/database/listenarr.db" "SELECT DISTINCT AudiobookId FROM AudiobookFiles"); do
    curl -sS -o "$answers/rename.json" -w "rename preview of $id: %{http_code}\n" -X POST -H 'Content-Type: application/json' -d '{}' \
      "http://127.0.0.1:4545/api/v1/library/$id/rename/preview"
    head -c 400 "$answers/rename.json"; echo
  done
  grep -E 'fail:|crit:|\[ERR|\[FTL' "$answers/start.log" | sort | uniq -c | head -8
  kill "$pid"; wait "$pid" 2> /dev/null
  "$rust" --data "$root" --look > "$answers/rust.log" 2>&1 & pid=$!
  if ! wait_for http://127.0.0.1:4546; then echo "::error::The Rust version did not start again on $root"; cat "$answers/rust.log"; failed=1; continue; fi
  for what in $list; do get http://127.0.0.1:4546 "$what" > "$answers/new/$what.json"; done
  kill "$pid"; wait "$pid" 2> /dev/null
  if ! diff -u "$answers/old" "$answers/new" | head -80; then echo "::error::They do not say the same about $root"; failed=1; fi
done
exit $failed
