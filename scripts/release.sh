#!/usr/bin/env bash
# Tags the version from Cargo.toml as v<version> and pushes the tag.
# The tag starts the release workflow on GitHub (.github/workflows/release.yml).
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

fail() {
    echo "release: $*" >&2
    exit 1
}

version="$(cargo pkgid | sed 's/.*[#@]//')"
tag="v$version"

# The workflow builds with --locked: a Cargo.lock that does not match Cargo.toml fails there.
cargo metadata --locked --format-version 1 >/dev/null 2>&1 ||
    fail "Cargo.lock does not match Cargo.toml: run cargo build and commit Cargo.lock"

branch="$(git symbolic-ref --quiet --short HEAD || true)"
[ "$branch" = "main" ] || fail "not on main (on '${branch:-detached HEAD}')"

git diff --quiet HEAD || fail "uncommitted changes in tracked files"

git fetch --quiet --no-tags origin main
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] ||
    fail "HEAD is not origin/main: push main first"

if git rev-parse --quiet --verify "refs/tags/$tag" >/dev/null; then
    fail "tag $tag exists locally"
fi
if git ls-remote --exit-code --tags origin "refs/tags/$tag" >/dev/null; then
    fail "tag $tag exists on origin"
fi

git tag -a "$tag" -m "Release $version"
git push --quiet origin "$tag"
echo "Pushed $tag. Build: https://github.com/flauschke/toyota-ks858-punch-cards/actions"
