#!/usr/bin/env bash
# Copies ../shared into the NewsroomKit resources so the app carries the same tokens, strings,
# prompts, fixtures, ontology, patterns, breakers, lenses, packs, harvest sources, the guide, story steps and the source atlas as Windows and Linux. Run before every build (build.sh does).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
rm -rf "$here/Sources/NewsroomKit/Shared"
mkdir -p "$here/Sources/NewsroomKit/Shared"
cp -R "$here/../shared/design" "$here/../shared/strings" "$here/../shared/prompts" "$here/../shared/fixtures" "$here/../shared/schema" "$here/../shared/ontology" "$here/../shared/patterns" "$here/../shared/breakers" "$here/../shared/lenses" "$here/../shared/packs" "$here/../shared/harvest" "$here/../shared/guide" "$here/../shared/stories" "$here/../shared/atlas" "$here/Sources/NewsroomKit/Shared/" 2>/dev/null || true
