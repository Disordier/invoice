//! What the content of an attachment is, told by its bytes: the name and the
//! declared format are the sender's claim.

use std::io::{self, Read};

/// The largest image that the interface is given to show: a small file can
/// hold one that takes gigabytes to draw. The same as for the images of a PDF.
const MAX_PIXELS: u64 = 100_000_000;

/// How many bytes tell the kind.
const HEAD: usize = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Pdf,
    Png,
    Jpeg,
    Bmp,
    /// Recognised to be said, as they are not shown.
    Zip,
    Program,
}

impl Kind {
    /// For the user.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Pdf => "PDF",
            Kind::Png => "PNG",
            Kind::Jpeg => "JPEG",
            Kind::Bmp => "BMP",
            Kind::Zip => "ZIP",
            Kind::Program => "programma",
        }
    }

    /// The type of what the interface can show.
    pub fn mime(self) -> Option<&'static str> {
        match self {
            Kind::Pdf => Some("application/pdf"),
            Kind::Png => Some("image/png"),
            Kind::Jpeg => Some("image/jpeg"),
            Kind::Bmp => Some("image/bmp"),
            Kind::Zip | Kind::Program => None,
        }
    }
}

/// Why an image is not shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refusal {
    TooLarge,
    Unmeasured,
}

impl Refusal {
    pub fn message(self) -> &'static str {
        match self {
            Refusal::TooLarge => "Immagine troppo grande per l'anteprima.",
            Refusal::Unmeasured => "Le dimensioni dell'immagine non si possono leggere.",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Content {
    pub kind: Option<Kind>,
    pub refusal: Option<Refusal>,
}

/// Reads the width and height from the start of an image of one kind.
type Dimensions = fn(&mut dyn Read) -> Option<(u64, u64)>;

/// Reads as much of `content` as it takes: for an image, up to its dimensions.
pub(super) fn examine(content: &mut dyn Read) -> Content {
    let mut head = Vec::new();
    // What cannot be read is told by the engine.
    let _ = (&mut *content).take(HEAD as u64).read_to_end(&mut head);
    let kind = kind(&head);
    let dimensions: Option<Dimensions> = match kind {
        Some(Kind::Png) => Some(png),
        Some(Kind::Jpeg) => Some(jpeg),
        Some(Kind::Bmp) => Some(bmp),
        _ => None,
    };
    let refusal = dimensions.and_then(|read| match read(&mut head.as_slice().chain(content)) {
        Some((width, height)) if width > 0 && height > 0 => width
            .checked_mul(height)
            .is_none_or(|pixels| pixels > MAX_PIXELS)
            .then_some(Refusal::TooLarge),
        _ => Some(Refusal::Unmeasured),
    });
    Content { kind, refusal }
}

fn kind(head: &[u8]) -> Option<Kind> {
    if head.starts_with(b"%PDF") {
        Some(Kind::Pdf)
    } else if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Kind::Png)
    } else if head.starts_with(b"\xff\xd8\xff") {
        Some(Kind::Jpeg)
    // Two letters would be little: the reserved bytes of its header are zero.
    } else if head.starts_with(b"BM") && head.len() >= HEAD && head[6..10] == [0; 4] {
        Some(Kind::Bmp)
    } else if head.starts_with(b"PK\x03\x04") {
        Some(Kind::Zip)
    // Likewise: the header of a program of Windows has zeros.
    } else if head.starts_with(b"\x7fELF") || head.starts_with(b"MZ") && head.contains(&0) {
        Some(Kind::Program)
    } else {
        None
    }
}

fn bytes<const N: usize>(from: &mut dyn Read) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn skip(from: &mut dyn Read, length: u64) -> Option<()> {
    let skipped = io::copy(&mut from.take(length), &mut io::sink()).ok()?;
    (skipped == length).then_some(())
}

/// The width and height in the first chunk, which must be `IHDR`.
fn png(from: &mut dyn Read) -> Option<(u64, u64)> {
    skip(from, 12)?;
    if &bytes::<4>(from)? != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes(from)?);
    let height = u32::from_be_bytes(bytes(from)?);
    Some((width.into(), height.into()))
}

/// The dimensions in the frame header, going from one marker to the next.
/// Nothing is guessed: whatever is out of place gives none.
fn jpeg(from: &mut dyn Read) -> Option<(u64, u64)> {
    skip(from, 2)?;
    loop {
        if bytes(from)? != [0xff] {
            return None;
        }
        let mut marker = 0xff;
        while marker == 0xff {
            [marker] = bytes(from)?;
        }
        match marker {
            // Without a length.
            0x01 | 0xd0..=0xd7 => {}
            // The end, or the image with no header before it.
            0x00 | 0xd8..=0xda => return None,
            // A frame header: those between are tables.
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                skip(from, 3)?;
                let height = u16::from_be_bytes(bytes(from)?);
                let width = u16::from_be_bytes(bytes(from)?);
                return Some((width.into(), height.into()));
            }
            _ => {
                let length = u16::from_be_bytes(bytes(from)?);
                skip(from, u64::from(length.checked_sub(2)?))?;
            }
        }
    }
}

/// The dimensions in the information header, of whatever version.
fn bmp(from: &mut dyn Read) -> Option<(u64, u64)> {
    skip(from, 14)?;
    match u32::from_le_bytes(bytes(from)?) {
        12 => {
            let width = u16::from_le_bytes(bytes(from)?);
            let height = u16::from_le_bytes(bytes(from)?);
            Some((width.into(), height.into()))
        }
        16.. => {
            let width = i32::from_le_bytes(bytes(from)?);
            // Negative for an image stored from the top.
            let height = i32::from_le_bytes(bytes(from)?);
            Some((u64::try_from(width).ok()?, height.unsigned_abs().into()))
        }
        _ => None,
    }
}
