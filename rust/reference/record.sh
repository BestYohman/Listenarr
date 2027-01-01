#!/usr/bin/env bash
# Starts the C# version with the books of seed.sql and keeps its database layout and its answers.
# Usage: record.sh <folder of the program> <folder for the recordings>
set -euo pipefail
app="$1"; out="$(mkdir -p "$2" && cd "$2" && pwd)"; here="$(cd "$(dirname "$0")" && pwd)"
root=/tmp/listenarr-reference
rm -rf "$root" "${out:?}"/*; mkdir -p "$root/config"
export LISTENARR_CONTENT_ROOT="$root" LISTENARR_DISABLE_HOSTED_SERVICES=true TZ=UTC
export ASPNETCORE_URLS=http://127.0.0.1:4545 DOTNET_gcServer=0
base=http://127.0.0.1:4545

start() {
  (cd "$app" && exec dotnet Listenarr.Api.dll) > "$out/../start.log" 2>&1 & pid=$!
  for _ in $(seq 60); do
    curl -fsS "$base/api/v1/system/ready" > /dev/null 2>&1 && return
    kill -0 "$pid" 2> /dev/null || break
    sleep 1
  done
  tail -40 "$out/../start.log"; exit 1
}
stop() { kill "$pid"; wait "$pid" 2> /dev/null || true; }

start; stop
db="$(find "$root" -name listenarr.db | head -1)"
echo "Database: ${db#"$root"/}"
find "$root" -type f | sed "s|$root/||" | sort > "$out/files.txt"
sqlite3 "$db" .schema > "$out/schema.sql"
# What a new installation starts with. Keys are made up on the spot, so they are left out.
sqlite3 "$db" .dump | grep '^INSERT' | grep -viE 'ApiKey|UserSessions' > "$out/first-rows.sql" || true
sed -E 's/("[^"]*([Kk]ey|[Pp]assword)[^"]*": *)"[^"]+"/\1"hidden"/' "$root/config/config.json" > "$out/config.json" || true

[ -s "$here/seed.sql" ] && sqlite3 "$db" < "$here/seed.sql"
start
while IFS=$'\t' read -r name path; do
  [ -n "$name" ] || continue
  curl -sS -o "$out/$name.json" -w "%{http_code}\t$name\t$path\n" "$base$path"
done < "$here/requests.tsv" | tee "$out/status.tsv"
echo "Memory: $(ps -o rss= -p "$pid" | awk '{printf "%.0f MB", $1/1024}')"
stop
for f in "$out"/*.json; do python3 -m json.tool --no-ensure-ascii "$f" > "$f.new" 2> /dev/null && mv "$f.new" "$f" || rm -f "$f.new"; done
cp "$db" "$out/test.db"; sqlite3 "$out/test.db" "PRAGMA journal_mode=DELETE; VACUUM;" > /dev/null
rm -f "$out/../start.log"
# A secret as the C# version hides it, with a key that is only for this.
rm -rf /tmp/secret; cp -r "$here/secret" /tmp/secret
dotnet run --project /tmp/secret -- "$out/secret"
