#!/usr/bin/env bash
# VirusTotal helper for the release job (needs VT_API_KEY; the free API allows 4 requests a minute).
#   virustotal.sh upload FILE       send FILE to be scanned
#   virustotal.sh report TAG FILE…  wait for the scans and add the results to release TAG's notes
set -euo pipefail
api=https://www.virustotal.com/api/v3
ids=${RUNNER_TEMP:-/tmp}/virustotal
mkdir -p "$ids"

case "$1" in
  upload)
    f=$2
    id=$(curl -sSf -X POST "$api/files" -H "x-apikey: $VT_API_KEY" -F "file=@$f" | jq -r .data.id)
    [ -n "$id" ] && [ "$id" != null ]
    echo "$id" > "$ids/$(basename "$f").id"
    echo "Sent $f to VirusTotal (analysis $id)"
    ;;
  report)
    tag=$2
    shift 2
    summary=()
    flagged=0
    for f in "$@"; do
      name=$(basename "$f")
      id=$(cat "$ids/$name.id" 2>/dev/null || true)
      [ -n "$id" ] || continue
      result="$name: still being scanned"
      # Up to about 10 minutes per file.
      for _ in $(seq 1 20); do
        sleep 30
        r=$(curl -sS "$api/analyses/$id" -H "x-apikey: $VT_API_KEY" || true)
        if [ "$(jq -r '.data.attributes.status // empty' <<<"$r")" = completed ]; then
          bad=$(jq '.data.attributes.stats | .malicious + .suspicious' <<<"$r")
          total=$(jq '.data.attributes.stats | .malicious + .suspicious + .undetected + .harmless' <<<"$r")
          result="$name: $bad of $total engines flag it"
          if [ "$bad" -gt 0 ]; then
            who=$(jq -r '[.data.attributes.results | to_entries[] | select(.value.category == "malicious" or .value.category == "suspicious") | "\(.key) (\(.value.result))"] | join(", ")' <<<"$r")
            result="$result: $who"
            flagged=1
          fi
          break
        fi
      done
      echo "$result"
      summary+=("$result")
    done
    [ ${#summary[@]} -gt 0 ] || exit 0
    notes=$(mktemp)
    gh release view "$tag" --repo "$GITHUB_REPOSITORY" --json body --jq .body > "$notes"
    for s in "${summary[@]}"; do
      echo "#### VirusTotal at release time: $s" >> "$notes"
    done
    gh release edit "$tag" --repo "$GITHUB_REPOSITORY" --notes-file "$notes"
    if [ "$flagged" = 1 ]; then
      echo "::warning::Some antivirus engines flag this release on VirusTotal. If it's a false positive, report it to those vendors."
    fi
    ;;
  *)
    echo "usage: virustotal.sh upload FILE | report TAG FILE..." >&2
    exit 2
    ;;
esac
