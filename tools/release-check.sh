#!/bin/sh
# tools/release-check.sh <tag>: is the tag the one of this version?
# Prints the version if the tag is "v" and the version of the workspace;
# otherwise says both on stderr and exits with 1. Cargo is not needed.
# CARGO_TOML: another file to read, for the tests.
set -eu

tag=${1-}
manifest=${CARGO_TOML:-$(dirname "$0")/../Cargo.toml}
version=$(awk -F '"' '
    /^\[/ { inside = ($0 ~ /^\[workspace\.package\]/) }
    inside && /^version[ \t]*=/ { print $2; exit }
' "$manifest")

if [ -z "$version" ]; then
    echo "release-check: tag '$tag', but no version under [workspace.package] in $manifest" >&2
    exit 1
fi
if [ "$tag" != "v$version" ]; then
    echo "release-check: the tag is '$tag' but the version in Cargo.toml is $version: the tag must be 'v$version'" >&2
    exit 1
fi
echo "$version"
