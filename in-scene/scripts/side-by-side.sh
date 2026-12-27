#!/usr/bin/env bash
# Gives a built, unsigned IPA its own app ID and name, so it installs next to the normal Nuvio.
# Usage: side-by-side.sh <input.ipa> <output.ipa>
set -euo pipefail
input="$(cd "$(dirname "$1")" && pwd -P)/$(basename "$1")"
mkdir -p "$(dirname "$2")"
output="$(cd "$(dirname "$2")" && pwd -P)/$(basename "$2")"
work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT
unzip -q "${input}" -d "${work}"
app="$(find "${work}/Payload" -maxdepth 1 -name '*.app' -print -quit)"
buddy=/usr/libexec/PlistBuddy
id="$("${buddy}" -c 'Print :CFBundleIdentifier' "${app}/Info.plist")"
new_id="${id}.inscene"
"${buddy}" -c "Set :CFBundleIdentifier ${new_id}" "${app}/Info.plist"
"${buddy}" -c 'Set :CFBundleDisplayName Nuvio In Scene' "${app}/Info.plist" 2>/dev/null ||
    "${buddy}" -c 'Add :CFBundleDisplayName string Nuvio In Scene' "${app}/Info.plist"
# A number of its own for every build, so two test builds can be told apart.
build="$("${buddy}" -c 'Print :CFBundleVersion' "${app}/Info.plist").${GITHUB_RUN_NUMBER:-0}"
"${buddy}" -c "Set :CFBundleVersion ${build}" "${app}/Info.plist"
for extension in "${app}"/PlugIns/*.appex; do
    # An extension's ID must start with its app's.
    name="$("${buddy}" -c 'Print :CFBundleIdentifier' "${extension}/Info.plist")"
    "${buddy}" -c "Set :CFBundleIdentifier ${new_id}.${name##*.}" "${extension}/Info.plist"
    "${buddy}" -c "Set :CFBundleVersion ${build}" "${extension}/Info.plist"
done
rm -f "${output}"
(cd "${work}" && zip -qry "${output}" Payload)
echo "${id} -> ${new_id}"
