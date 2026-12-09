#!/usr/bin/env bash
# Publish wiki/*.md to the GitHub Wiki repository.
# Usage: scripts/sync-wiki.sh [--push]
#   (no args)  clone the wiki, apply wiki/ and show what would change
#   --push     commit and push the change to the wiki
# WIKI_REMOTE overrides the wiki git URL (default: origin URL with .wiki.git).
set -euo pipefail

push=false
case "${1:-}" in
  '') ;;
  --push) push=true ;;
  -h|--help) sed -n '2,6p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
  *) echo "Unknown argument: $1" >&2; exit 2 ;;
esac

root=$(git rev-parse --show-toplevel)
src="$root/wiki"
[[ -d "$src" ]] || { echo "Missing $src" >&2; exit 1; }
command -v rsync >/dev/null || { echo "rsync is required" >&2; exit 1; }

origin=$(git -C "$root" remote get-url origin)
remote=${WIKI_REMOTE:-${origin%.git}.wiki.git}
sha=$(git -C "$root" rev-parse --short HEAD)

if $push && [[ -n $(git -C "$root" status --porcelain -- wiki) ]]; then
  echo "wiki/ has uncommitted changes; commit them first so the wiki matches $sha" >&2
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

git clone --quiet --depth 1 "$remote" "$work/wiki"
rsync -a --delete --exclude .git "$src/" "$work/wiki/"

cd "$work/wiki"
git add -A
if git diff --cached --quiet; then
  echo "Wiki is up to date with wiki/ at $sha."
  exit 0
fi

echo "Changes to publish ($remote):"
git diff --cached --stat
if ! $push; then
  echo "Dry run. Re-run with --push to publish."
  exit 0
fi

git commit --quiet -m "Sync wiki from gemini-chan-tui@$sha"
git push --quiet origin HEAD
echo "Published wiki from $sha."
