#!/usr/bin/env bash
# Regenerates the signed test fixtures with openssl. Run from anywhere.
# The signer key and certificate are throwaway TEST material: they are created
# only when missing, so that every fixture keeps the same signer.
set -euo pipefail

fixtures="$(cd "$(dirname "$0")/.." && pwd)/crates/core/tests/fixtures"
cd "$fixtures"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

make_signer() { # name subject [openssl options for the key]
    if [[ ! -f $1.key || ! -f $1.crt ]]; then
        openssl req -x509 "${@:3}" -nodes -days 36500 -subj "$2" \
            -keyout "$1.key" -out "$1.crt" 2>/dev/null
    fi
}
make_signer test_signer "/CN=Test Firmatario/O=Test/C=IT" -newkey rsa:2048
make_signer test_signer_ec "/CN=Test Firmatario EC/O=Test/C=IT" \
    -newkey ec -pkeyopt ec_paramgen_curve:P-256
make_signer test_signer_ec384 "/CN=Test Firmatario EC384/O=Test/C=IT" \
    -newkey ec -pkeyopt ec_paramgen_curve:P-384

sign_as() { # signer input output [extra openssl options]
    openssl cms -sign -binary -nodetach -outform DER \
        -signer "$1.crt" -inkey "$1.key" "${@:4}" -in "$2" -out "$3"
}
sign() { sign_as test_signer "$@"; }

sign ordinaria.xml ordinaria.xml.p7m
base64 ordinaria.xml.p7m > ordinaria_b64.xml.p7m
# The digest algorithm inside the signature without NULL parameters.
python3 "$fixtures/../../../../tools/sign-without-null.py" ordinaria.xml.p7m test_signer.key ordinaria_senza_null.xml.p7m
sign ordinaria.xml.p7m ordinaria_doppia.xml.p7m.p7m
# BER: indefinite lengths and chunked content, as streaming signers write it.
sign ordinaria.xml ordinaria_ber.xml.p7m -stream -indef

# One letter of the supplier's name changed after signing.
LC_ALL=C sed 's/ALFA SRL/ALFA SRI/' ordinaria.xml.p7m > ordinaria_manomessa.xml.p7m

# Signed, but not an invoice.
printf '%%PDF-1.4\n%% contratto di prova\n%%%%EOF\n' > "$work/contratto.pdf"
sign "$work/contratto.pdf" contratto.pdf.p7m

# With the signingCertificateV2 attribute, as real CAdES signatures have.
sign ordinaria.xml ordinaria_pss.xml.p7m -cades -keyopt rsa_padding_mode:pss
sign_as test_signer_ec ordinaria.xml ordinaria_ec.xml.p7m -cades
# P-384 with a digest as long as the curve, inside one with a shorter digest.
sign_as test_signer_ec384 ordinaria.xml "$work/inner.p7m" -md sha384
sign_as test_signer_ec384 "$work/inner.p7m" ordinaria_ec384.xml.p7m.p7m -md sha256

# XAdES: only the data to extract is real, the signature value is made up.
certificate="$(sed '/-----/d' test_signer.crt | tr -d '\r\n')"
cat > "$work/signature.xml" <<XML
<ds:Signature xmlns:ds="http://www.w3.org/2000/09/xmldsig#" Id="firma"><ds:SignedInfo><ds:CanonicalizationMethod Algorithm="http://www.w3.org/TR/2001/REC-xml-c14n-20010315"/><ds:SignatureMethod Algorithm="http://www.w3.org/2001/04/xmldsig-more#rsa-sha256"/><ds:Reference URI=""><ds:DigestMethod Algorithm="http://www.w3.org/2001/04/xmlenc#sha256"/><ds:DigestValue>AAAA</ds:DigestValue></ds:Reference></ds:SignedInfo><ds:SignatureValue>AAAA</ds:SignatureValue><ds:KeyInfo><ds:X509Data><ds:X509Certificate>$certificate</ds:X509Certificate></ds:X509Data></ds:KeyInfo><ds:Object><xades:QualifyingProperties xmlns:xades="http://uri.etsi.org/01903/v1.3.2#" Target="#firma"><xades:SignedProperties><xades:SignedSignatureProperties><xades:SigningTime>2026-03-16T10:00:00Z</xades:SigningTime></xades:SignedSignatureProperties></xades:SignedProperties></xades:QualifyingProperties></ds:Object></ds:Signature>
XML
awk -v signature="$work/signature.xml" '
    /<\/([a-z0-9]+:)?FatturaElettronica>/ { while ((getline line < signature) > 0) print line }
    { print }' ordinaria.xml > ordinaria_xades.xml

# RFC 3161 token, from a timestamp authority that exists only during this run.
cat > "$work/tsa.cnf" <<'CNF'
[req]
distinguished_name = dn
[dn]
[ext]
extendedKeyUsage = critical,timeStamping
[tsa]
serial = $ENV::WORK/serial
default_policy = 1.2.3.4.5
signer_digest = sha256
digests = sha256
clock_precision_digits = 3
tsa_name = yes
ess_cert_id_alg = sha256
CNF
export WORK="$work"
echo 01 > "$work/serial"
openssl req -x509 -newkey rsa:2048 -nodes -days 36500 -config "$work/tsa.cnf" -extensions ext \
    -subj "/CN=Test Marca/O=Test TSA/C=IT" -keyout "$work/tsa.key" -out "$work/tsa.crt" 2>/dev/null
openssl ts -query -data ordinaria.xml.p7m -sha256 -cert -out "$work/query.tsq" 2>/dev/null
openssl ts -reply -config "$work/tsa.cnf" -section tsa -queryfile "$work/query.tsq" \
    -signer "$work/tsa.crt" -inkey "$work/tsa.key" -token_out -out marca.tst 2>/dev/null

# The .tsd fixtures are built in memory by tests/common/tsd.rs, the envelopes
# with unusual or broken signatures by tests/verify.rs.
