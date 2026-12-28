#!/usr/bin/env bash
# Brings a Nuvio Enhanced release into this branch, as one commit. Stops, changing nothing, if the two don't fit.
# The release's own commits are left out: they can change workflow files, which GitHub won't let a workflow push.
# Usage: update-nuvio.sh <release tag>
set -euo pipefail
new="$1"
old="$(cat in-scene/nuvio-version)"
source="${NUVIO_SOURCE:-https://github.com/luqmanfadlli/NuvioMobile-Enhanced.git}"
if [[ ! "${new}" =~ ^[0-9A-Za-z.-]+$ ]]; then echo "Odd release name: ${new}"; exit 1; fi
git fetch --quiet --depth=1 --no-tags "${source}" "refs/tags/${old}:refs/nuvio/old" "refs/tags/${new}:refs/nuvio/new"
if ! result="$(git merge-tree --write-tree --name-only --merge-base=refs/nuvio/old HEAD refs/nuvio/new)"; then
    echo "::error::Nuvio ${new} and In Scene change the same code, so it needs a merge by hand."
    echo "${result}" | tail -n +2
    exit 1
fi
git read-tree -u --reset "$(head -n 1 <<< "${result}")"
git rm -rq --cached .github
rm -rf .github
git checkout -q HEAD -- .github
echo "${new}" > in-scene/nuvio-version
git add in-scene/nuvio-version
git commit -qm "Update to Nuvio Enhanced ${new}"
echo "Updated from ${old} to ${new}"
