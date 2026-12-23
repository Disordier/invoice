//! The base64 found in invoices, envelopes and signatures, read in the same way
//! everywhere.

use base64::Engine;
use base64::alphabet;
use base64::engine::general_purpose::{GeneralPurpose, PAD_INDIFFERENT};

const BASE64: GeneralPurpose = GeneralPurpose::new(&alphabet::STANDARD, PAD_INDIFFERENT);

/// Decodes `text`, ignoring ASCII white space. Line wrapping and missing
/// padding are common in real files; any other character is refused.
pub(crate) fn decode(text: &[u8]) -> Option<Vec<u8>> {
    let mut text = text.to_vec();
    text.retain(|b| !b.is_ascii_whitespace());
    BASE64.decode(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_and_missing_padding_are_accepted() {
        for text in ["Y2lhbw==", "Y2lhbw", " Y2\r\nlh\tbw=\n=", "Y2lhbw=\n="] {
            assert_eq!(decode(text.as_bytes()).as_deref(), Some(&b"ciao"[..]));
        }
        assert_eq!(decode(b" \n").as_deref(), Some(&b""[..]));
    }

    #[test]
    fn anything_else_is_refused() {
        // Among them the other alphabet, a wrong length and data after the end.
        for text in ["Y2lh-w==", "Y2lh_w", "Y2lhb", "Y2lhbw==Y2", "Y2\0lhbw", "%"] {
            assert_eq!(decode(text.as_bytes()), None, "{text}");
        }
    }
}
