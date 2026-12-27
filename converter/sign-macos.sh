#!/usr/bin/env bash
# Signs the converter's programs with the Developer ID in APPLE_SIGNING_IDENTITY, for a release on macOS. `fetch.mjs` has signed
# them without an identity, which is enough on the own computer, but Apple notarizes an app only when everything in it that can run
# is signed. Tauri signs its own programs and not what lies in the resources.
set -euo pipefail
cd "$(dirname "$0")/runtime"
alone=$(mktemp -d)
trap 'rm -rf "${alone:?}"' EXIT
count=0
while IFS= read -r -d '' file; do
  case "$(file -b "$file")" in Mach-O*) ;; *) continue ;; esac
  # Not in its place, where codesign would take it for a complete framework (see `signAgain` in fetch.mjs).
  name=$(basename "$file")
  mv "$file" "$alone/$name"
  codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$alone/$name"
  mv "$alone/$name" "$file"
  count=$((count + 1))
done < <(find . -type f -print0)
[ "$count" -gt 0 ] || { echo "::error::the converter has no program to sign"; exit 1; }
echo "signed $count programs of the converter"
