#!/usr/bin/env bash
# Publishes the GitHub Release for the version in Cargo.toml, unless that version was already
# released. The notes get each file's SHA-256 and, when VT_API_KEY is set, a VirusTotal link.
# Run from the repository root by the release job, with the built files in dist/.
set -euo pipefail

files=(dist/TabWheel.exe dist/TabWheel-linux-x86_64.tar.gz)
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n1)
tag="v${version}"
out=${GITHUB_OUTPUT:-/dev/null}
echo "version=$version" >> "$out"
echo "tag=$tag" >> "$out"

if gh release view "$tag" --repo "$GITHUB_REPOSITORY" >/dev/null 2>&1; then
  echo "Release $tag already exists. Bump version in Cargo.toml to publish a new one."
  echo "created=false" >> "$out"
  exit 0
fi

# Send the files to VirusTotal first, so the links in the notes already show a scan.
scanned=false
if [ -n "${VT_API_KEY:-}" ]; then
  scanned=true
  for f in "${files[@]}"; do
    bash packaging/release/virustotal.sh upload "$f" || { echo "::warning::Couldn't send $f to VirusTotal"; scanned=false; }
  done
fi

notes=$(mktemp)
gh api "repos/$GITHUB_REPOSITORY/releases/generate-notes" -f tag_name="$tag" -f target_commitish="$GITHUB_SHA" --jq .body > "$notes"
# Headings on purpose: the app's update prompt skips heading lines when it summarises the notes.
{
  echo
  echo "### Check your download"
  for f in "${files[@]}"; do
    sum=$(sha256sum "$f" | cut -d' ' -f1)
    line="#### \`$(basename "$f")\` SHA-256 \`$sum\`"
    if [ "$scanned" = true ]; then
      line="$line · [VirusTotal scan](https://www.virustotal.com/gui/file/$sum)"
    fi
    echo "$line"
  done
  if [ "${ATTESTED:-}" = true ]; then
    echo "#### Built by GitHub Actions from ${GITHUB_SHA:0:7}. Check with \`gh attestation verify TabWheel.exe --repo $GITHUB_REPOSITORY\`"
  fi
} >> "$notes"

gh release create "$tag" "${files[@]}" --repo "$GITHUB_REPOSITORY" --target "$GITHUB_SHA" \
  --title "TabWheel $tag" --notes-file "$notes"
echo "created=true" >> "$out"
echo "scanned=$scanned" >> "$out"
echo "exe_sha256=$(sha256sum dist/TabWheel.exe | cut -d' ' -f1)" >> "$out"
