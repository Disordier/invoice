use der::asn1::ObjectIdentifier;
use p256::ecdsa::signature::hazmat::PrehashVerifier;
use p256::pkcs8::DecodePublicKey;
use rsa::traits::PublicKeyParts;
use sha2::{Digest, Sha256, Sha384, Sha512};

use super::{Integrity, UNREADABLE, not_verified, oid};
use crate::ber::{Element, children_of, only_child, read_oid, read_small_integer, tag};

/// Below this size RSA keys are no longer considered secure.
const MIN_RSA_BITS: u32 = 2048;

const UNREADABLE_KEY: &str = "la chiave pubblica del certificato non è utilizzabile";
const INCONSISTENT: &str = "gli algoritmi dichiarati nella firma non sono coerenti tra loro";
const PSS_PARAMETERS: &str = "parametri RSASSA-PSS non supportati";

fn unsupported(algorithm: impl std::fmt::Display) -> Integrity {
    Integrity::NotVerified(format!("algoritmo non supportato: {algorithm}"))
}

fn insecure(algorithm: impl std::fmt::Display) -> Integrity {
    Integrity::NotVerified(format!("algoritmo non più considerato sicuro: {algorithm}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hash {
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    /// Reads the `AlgorithmIdentifier` of a digest.
    pub(super) fn read(algorithm: Element) -> Result<Self, Integrity> {
        let (algorithm, _) = read_algorithm(algorithm)?;
        match algorithm {
            oid::SHA256 => Ok(Self::Sha256),
            oid::SHA384 => Ok(Self::Sha384),
            oid::SHA512 => Ok(Self::Sha512),
            oid::SHA1 => Err(insecure("SHA-1")),
            oid::MD5 => Err(insecure("MD5")),
            other => Err(unsupported(other)),
        }
    }

    /// What precedes the digest in a PKCS#1 v1.5 signature when the hash
    /// algorithm is written without the NULL parameters. RFC 4055 asks
    /// verifiers to accept both forms, and signing services in use for Italian
    /// invoices produce this one.
    fn digest_info_without_parameters(self) -> &'static [u8] {
        match self {
            Self::Sha256 => b"\x30\x2f\x30\x0b\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x01\x04\x20",
            Self::Sha384 => b"\x30\x3f\x30\x0b\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x02\x04\x30",
            Self::Sha512 => b"\x30\x4f\x30\x0b\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x03\x04\x40",
        }
    }

    pub(super) fn digest(self, data: &[u8]) -> Vec<u8> {
        match self {
            Self::Sha256 => Sha256::digest(data).to_vec(),
            Self::Sha384 => Sha384::digest(data).to_vec(),
            Self::Sha512 => Sha512::digest(data).to_vec(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scheme {
    RsaPkcs1,
    RsaPss { salt_length: usize },
    Ecdsa,
}

impl Scheme {
    /// Reads the signature `AlgorithmIdentifier`, which must agree with the
    /// digest algorithm declared by the signer.
    pub(super) fn read(algorithm: Element, digest: Hash) -> Result<Self, Integrity> {
        let (algorithm, parameters) = read_algorithm(algorithm)?;
        let (scheme, hash) = match algorithm {
            oid::RSA => (Self::RsaPkcs1, digest),
            oid::SHA256_RSA => (Self::RsaPkcs1, Hash::Sha256),
            oid::SHA384_RSA => (Self::RsaPkcs1, Hash::Sha384),
            oid::SHA512_RSA => (Self::RsaPkcs1, Hash::Sha512),
            oid::RSA_PSS => read_pss_parameters(parameters)?,
            oid::SHA256_ECDSA => (Self::Ecdsa, Hash::Sha256),
            oid::SHA384_ECDSA => (Self::Ecdsa, Hash::Sha384),
            oid::SHA512_ECDSA => (Self::Ecdsa, Hash::Sha512),
            oid::SHA1_RSA | oid::SHA1_ECDSA => return Err(insecure("SHA-1")),
            oid::MD5_RSA => return Err(insecure("MD5")),
            other => return Err(unsupported(other)),
        };
        if hash != digest {
            return Err(not_verified(INCONSISTENT));
        }
        Ok(scheme)
    }
}

/// `RSASSA-PSS-params ::= SEQUENCE { hashAlgorithm [0] DEFAULT sha1,
/// maskGenAlgorithm [1] DEFAULT mgf1SHA1, saltLength [2] DEFAULT 20,
/// trailerField [3] DEFAULT 1 }`
fn read_pss_parameters(parameters: Option<Element>) -> Result<(Scheme, Hash), Integrity> {
    let refused = || not_verified(PSS_PARAMETERS);
    let fields = match parameters {
        Some(parameters) => children_of(parameters, tag::SEQUENCE).ok_or_else(refused)?,
        None => Vec::new(),
    };
    let known = [
        tag::CONTEXT_0,
        tag::CONTEXT_1,
        tag::CONTEXT_2,
        tag::CONTEXT_3,
    ];
    if !fields.is_sorted_by(|a, b| a.tag < b.tag) || fields.iter().any(|f| !known.contains(&f.tag))
    {
        return Err(refused());
    }
    let field = |tag| match fields.iter().find(|field| field.tag == tag) {
        Some(field) => only_child(*field).map(Some).ok_or_else(refused),
        None => Ok(None),
    };

    // The defaults rely on SHA-1.
    let hash = Hash::read(field(tag::CONTEXT_0)?.ok_or_else(|| insecure("SHA-1"))?)?;
    let mask = field(tag::CONTEXT_1)?.ok_or_else(|| insecure("SHA-1"))?;
    let (mask, mask_parameters) = read_algorithm(mask)?;
    if mask != oid::MGF1 {
        return Err(unsupported(mask));
    }
    if Hash::read(mask_parameters.ok_or_else(refused)?)? != hash {
        return Err(refused());
    }
    let salt_length = match field(tag::CONTEXT_2)? {
        Some(length) => read_small_integer(length).ok_or_else(refused)?,
        None => 20,
    };
    if let Some(trailer) = field(tag::CONTEXT_3)?
        && read_small_integer(trailer) != Some(1)
    {
        return Err(refused());
    }
    Ok((Scheme::RsaPss { salt_length }, hash))
}

pub(super) enum PublicKey {
    Rsa(rsa::PublicKey),
    P256(p256::ecdsa::VerifyingKey),
    P384(p384::ecdsa::VerifyingKey),
}

impl PublicKey {
    /// Reads a `SubjectPublicKeyInfo`.
    pub(super) fn read(info: Element) -> Result<Self, Integrity> {
        let unreadable = || not_verified(UNREADABLE_KEY);
        let fields = children_of(info, tag::SEQUENCE).ok_or_else(unreadable)?;
        let (algorithm, parameters) = read_algorithm(*fields.first().ok_or_else(unreadable)?)?;
        match algorithm {
            oid::RSA => {
                let key = rsa::PublicKey::from_public_key_der(info.raw);
                let key = key.map_err(|_| unreadable())?;
                let bits = key.n().bit_width();
                if bits < MIN_RSA_BITS {
                    return Err(insecure(format_args!("RSA a {bits} bit")));
                }
                Ok(Self::Rsa(key))
            }
            oid::EC_KEY => {
                let curve = parameters.as_ref().and_then(read_oid);
                match curve.ok_or_else(unreadable)? {
                    oid::P256 => p256::ecdsa::VerifyingKey::from_public_key_der(info.raw)
                        .map(Self::P256)
                        .map_err(|_| unreadable()),
                    oid::P384 => p384::ecdsa::VerifyingKey::from_public_key_der(info.raw)
                        .map(Self::P384)
                        .map_err(|_| unreadable()),
                    other => Err(unsupported(other)),
                }
            }
            other => Err(unsupported(other)),
        }
    }

    /// Verifies a signature over data whose digest, computed with `hash`, is
    /// `digest`.
    pub(super) fn verify(
        &self,
        scheme: Scheme,
        hash: Hash,
        digest: &[u8],
        signature: &[u8],
    ) -> Result<(), Integrity> {
        let intact = match (self, scheme) {
            (Self::Rsa(key), Scheme::RsaPkcs1) => {
                let usual = match hash {
                    Hash::Sha256 => key.pkcs1v15_verify_prehash::<Sha256>(digest, signature),
                    Hash::Sha384 => key.pkcs1v15_verify_prehash::<Sha384>(digest, signature),
                    Hash::Sha512 => key.pkcs1v15_verify_prehash::<Sha512>(digest, signature),
                };
                usual.is_ok() || {
                    let padding = rsa::Pkcs1v15Sign {
                        hash_len: Some(digest.len()),
                        prefix: hash.digest_info_without_parameters().into(),
                    };
                    key.verify(padding, digest, signature).is_ok()
                }
            }
            (Self::Rsa(key), Scheme::RsaPss { salt_length }) => match hash {
                Hash::Sha256 => key.verify(pss::<Sha256>(salt_length), digest, signature),
                Hash::Sha384 => key.verify(pss::<Sha384>(salt_length), digest, signature),
                Hash::Sha512 => key.verify(pss::<Sha512>(salt_length), digest, signature),
            }
            .is_ok(),
            (Self::P256(key), Scheme::Ecdsa) => p256::ecdsa::Signature::from_der(signature)
                .is_ok_and(|signature| key.verify_prehash(digest, &signature).is_ok()),
            (Self::P384(key), Scheme::Ecdsa) => p384::ecdsa::Signature::from_der(signature)
                .is_ok_and(|signature| key.verify_prehash(digest, &signature).is_ok()),
            _ => return Err(not_verified(INCONSISTENT)),
        };
        if intact {
            Ok(())
        } else {
            Err(Integrity::Invalid)
        }
    }
}

fn pss<D: Digest>(salt_length: usize) -> rsa::Pss<D> {
    rsa::Pss::new_with_salt(salt_length)
}

/// `AlgorithmIdentifier ::= SEQUENCE { algorithm, parameters OPTIONAL }`
fn read_algorithm(
    element: Element<'_>,
) -> Result<(ObjectIdentifier, Option<Element<'_>>), Integrity> {
    let read = || {
        let fields = children_of(element, tag::SEQUENCE)?;
        Some((read_oid(fields.first()?)?, fields.get(1).copied()))
    };
    read().ok_or_else(|| not_verified(UNREADABLE))
}
