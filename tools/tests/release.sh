#!/bin/sh
# The tests of the two tools of the releases: sh tools/tests/release.sh
# It stops at the first failure.
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fail() {
    echo "FAILED: $1" >&2
    exit 1
}

# release-check.sh, on a copy of Cargo.toml with another version.

# expect_check <exit code> <version in Cargo.toml> <tag>
expect_check() {
    name="release-check.sh '$3' with $2"
    # Before the version of the workspace, one that must not be taken for it.
    {
        printf '[workspace.metadata.other]\nversion = "9.9.9"\n\n'
        sed "s/^version = \".*\"/version = \"$2\"/" "$root/Cargo.toml"
    } >"$work/Cargo.toml"
    code=0
    CARGO_TOML="$work/Cargo.toml" "$root/tools/release-check.sh" "$3" \
        >"$work/out" 2>"$work/err" || code=$?
    [ "$code" -eq "$1" ] || fail "$name: exit code $code, not $1"
    if [ "$1" -eq 0 ]; then
        [ "$(cat "$work/out")" = "$2" ] || fail "$name: does not print the version"
        [ ! -s "$work/err" ] || fail "$name: writes on stderr"
    else
        [ ! -s "$work/out" ] || fail "$name: writes on stdout"
        [ "$(wc -l <"$work/err")" -eq 1 ] || fail "$name: not one line on stderr"
        grep -qF -- "'$3'" "$work/err" || fail "$name: does not name the tag"
        grep -qF -- "$2" "$work/err" || fail "$name: does not name the version"
    fi
}

expect_check 0 0.1.0 v0.1.0
expect_check 1 0.1.0 v0.1.1
expect_check 1 0.1.0 0.1.0
expect_check 0 0.1.0-rc.1 v0.1.0-rc.1
expect_check 1 0.1.0-rc.1 v0.1.0
expect_check 1 0.1.0 ''
# The dots are dots.
expect_check 1 0.1.0 v0x1.0

printf '[package]\nversion = "0.1.0"\n' >"$work/Cargo.toml"
if CARGO_TOML="$work/Cargo.toml" "$root/tools/release-check.sh" v >"$work/out" 2>&1; then
    fail "release-check.sh accepts a Cargo.toml without the version of the workspace"
fi

# release-notes.py

# notes <version> <signed macOS> <signed Windows>
notes() {
    name="release-notes.py, macOS $2, Windows $3"
    python3 "$root/tools/release-notes.py" --version "$1" \
        --signed-macos "$2" --signed-windows "$3" >"$work/notes" || fail "$name: exit code"
    # The first paragraph, on one line.
    awk '/^$/ { exit } { printf "%s ", $0 }' "$work/notes" >"$work/first"
}
has() {
    grep -qF -- "$1" "$work/notes" || fail "$name: «$1» is missing"
}
has_not() {
    ! grep -qiF -- "$1" "$work/notes" || fail "$name: «$1» must not be there"
}
first_has() {
    grep -qF -- "$1" "$work/first" || fail "$name: «$1» is not in the first paragraph"
}
windows_steps() {
    "$1" 'SmartScreen'
    "$1" 'Ulteriori informazioni'
    "$1" 'Esegui comunque'
}
macos_steps() {
    "$1" 'Privacy e sicurezza'
    "$1" 'Apri comunque'
}
# What every text has, signed or not.
always() {
    for file in "Fatture_$1_windows_x64-setup.exe" "Fatture_$1_macos_universal.dmg" \
        "Fatture_$1_linux_x64.deb" \
        "invoice_$1_windows_x64.zip" "invoice_$1_macos_universal.tar.gz" \
        "invoice_$1_linux_x64.tar.gz" SHA256SUMS.txt; do
        grep -F -- "\`$file\`" "$work/notes" | grep -q '^|' || fail "$name: $file is not in the table"
    done
    # Those seven and no other, under the two lines of the heading.
    [ "$(grep -c '^|' "$work/notes")" -eq 9 ] || fail "$name: not seven files in the table"
    has 'Get-FileHash'
    has 'shasum -a 256'
    has 'sha256sum'
    has 'sopra la versione precedente'
    has 'impostazioni'
    has 'caselle'
    # On Linux only the .deb is shipped.
    has "sudo apt install ./Fatture_$1_linux_x64.deb"
    has 'per Debian, Ubuntu e le distribuzioni derivate'
    has 'Per le altre distribuzioni non c'
    has_not 'AppImage'
    has_not 'chmod'
    has_not 'fuse3'
    # The command line for macOS is never signed, whatever the app is.
    has 'La riga di comando per macOS non è firmata'
    has 'xattr -d com.apple.quarantine invoice'
    has_not 'aggiornamento automatico'
    has_not 'aggiornamenti automatici'
}

notes 0.1.0 no no
always 0.1.0
first_has 'I pacchetti di questa versione non sono firmati'
windows_steps has
macos_steps has

notes 0.1.0-rc.1 yes no
always 0.1.0-rc.1
first_has 'app per macOS è firmata'
first_has 'riga di comando per macOS no'
has_not 'per macOS è firmato'
first_has 'per Windows non è firmato'
windows_steps has
macos_steps has_not

notes 0.1.0 no yes
always 0.1.0
first_has 'per Windows è firmato'
first_has 'per macOS non è firmato'
windows_steps has_not
macos_steps has

notes 0.1.0 yes yes
always 0.1.0
first_has 'app per macOS'
first_has 'riga di comando per macOS no'
has_not 'non sono firmati'
has_not 'non è firmato'
windows_steps has_not
macos_steps has_not

if python3 "$root/tools/release-notes.py" --version 0.1.0 --signed-macos '' \
    --signed-windows no >"$work/notes" 2>&1; then
    fail "release-notes.py accepts an empty answer on the signature"
fi

echo "release tools: ok"
