#!/usr/bin/env bash
# Prints the licence and notice files of every crate the released programs may contain, for the release archive.
set -euo pipefail
cargo metadata --format-version 1 --locked --all-features --filter-platform x86_64-unknown-linux-gnu |
  jq -r '.packages[] | select(.source != null) | [.name, .version, .license // "see files", .manifest_path] | @tsv' |
  sort | while IFS=$'\t' read -r name version license manifest; do
    printf '\n==== %s %s (%s)\n' "$name" "$version" "$license"
    find "$(dirname "$manifest")" -maxdepth 1 -type f \
      \( -iname 'licen[sc]e*' -o -iname 'copying*' -o -iname 'copyright*' -o -iname 'notice*' \) -print0 |
      sort -z | xargs -0 -r -I{} sh -c 'printf "\n-- %s\n\n" "$(basename "$1")"; cat "$1"' _ {}
  done
