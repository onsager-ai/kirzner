#!/bin/bash
set -euo pipefail

# Compare the audience HTTP response with the entry assets of the qualifying dist.
# The caller supplies a fresh scratch directory and stores any receipt privately.
[[ $# == 3 ]] || { printf 'Usage: %s ORIGIN DIST SCRATCH\n' "$0" >&2; exit 2; }
origin=${1%/}
dist=$2
scratch=$3
routes=(/ /campaigns /monitoring /credentials)

fetch() {
    local path=$1 target=$2 status
    status=$(curl -q --noproxy '*' -sS --globoff --connect-timeout 5 --max-time 20 \
        --header 'Cache-Control: no-cache' --output "$target" --write-out '%{http_code}' -- "$origin$path") || return
    [[ $status == 200 ]] || { printf 'Expected HTTP 200 on %s, got %s\n' "$path" "$status" >&2; return 1; }
}

inventory() {
    local asset="/assets/[A-Za-z0-9_.-]+\.(js|css)(\?[^\"'<>[:space:]#]*)?"
    /usr/bin/grep -Eo "[[:space:]](src|href)=(\"$asset\"|'$asset')" "$1" |
        sed -E "s/^[[:space:]]*(src|href)=[\"']/\1 /; s/[\"']\$//; s/\&amp;/\&/g" |
        LC_ALL=C sort -u
}

expected=$(inventory "$dist/index.html")
[[ $expected == *'src /assets/index-'* ]] || { printf 'No expected entry bundle\n' >&2; exit 1; }
for route in "${routes[@]}"; do
    fetch "$route" "$scratch/route.html"
    if [[ $(inventory "$scratch/route.html") != "$expected" ]]; then
        printf '%s serves stale or incomplete entry assets\n' "$route" >&2
        exit 1
    fi
done

while IFS= read -r reference; do
    path=${reference#* }
    fetch "$path" "$scratch/live-asset"
    if ! cmp -s -- "$dist${path%%\?*}" "$scratch/live-asset"; then
        printf '%s serves unexpected bytes\n' "$path" >&2
        exit 1
    fi
    printf 'Verified live asset %s\n' "$path"
done <<< "$expected"
printf 'Verified live routes %s\n' "${routes[*]}"
