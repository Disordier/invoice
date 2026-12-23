#!/usr/bin/env bash
# Regenerates the signed test fixtures with openssl. Run from anywhere.
# The signer key and certificate are throwaway TEST material: they are created
# only when missing, so that every fixture keeps the same signer.
set -euo pipefail

fixtures="$(cd "$(dirname "$0")/.." && pwd)/crates/core/tests/fixtures"
cd "$fixtures"

if [[ ! -f test_signer.key || ! -f test_signer.crt ]]; then
    openssl req -x509 -newkey rsa:2048 -nodes -days 36500 \
        -subj "/CN=Test Firmatario/O=Test/C=IT" \
        -keyout test_signer.key -out test_signer.crt 2>/dev/null
fi

sign() { # input output [extra openssl options]
    openssl cms -sign -binary -nodetach -outform DER "${@:3}" \
        -signer test_signer.crt -inkey test_signer.key -in "$1" -out "$2"
}

sign ordinaria.xml ordinaria.xml.p7m
base64 ordinaria.xml.p7m > ordinaria_b64.xml.p7m
sign ordinaria.xml.p7m ordinaria_doppia.xml.p7m.p7m
# BER: indefinite lengths and chunked content, as streaming signers write it.
sign ordinaria.xml ordinaria_ber.xml.p7m -stream -indef

# The .tsd fixtures are built in memory by tests/common/tsd.rs.
