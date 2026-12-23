//! Reads invoice files from disk, up to a maximum size.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// Largest invoice file that is read; real ones stay far below. The message of
/// [`ReadError::TooLarge`] states it.
const MAX_FILE_SIZE: u64 = 100 * 1024 * 1024;

/// Why a file could not be read; the messages are user-facing.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("Impossibile leggere il file.")]
    Io(#[from] io::Error),
    #[error("Il file è troppo grande: il massimo è 100 MB.")]
    TooLarge,
}

/// The content of an invoice file of any kind, refusing those over 100 MB.
///
/// Whoever opens a file named or found by the user must go through here: a
/// larger one could take all the memory.
pub fn read_invoice_file(path: &Path) -> Result<Vec<u8>, ReadError> {
    read_with_limit(path, MAX_FILE_SIZE)
}

pub(crate) fn read_with_limit(path: &Path, limit: u64) -> Result<Vec<u8>, ReadError> {
    let file = File::open(path)?;
    if file.metadata()?.len() > limit {
        return Err(ReadError::TooLarge);
    }
    // The file may grow meanwhile, or be a device or a pipe, without a size.
    read_up_to(file, limit)
}

fn read_up_to(source: impl Read, limit: u64) -> Result<Vec<u8>, ReadError> {
    let mut bytes = Vec::new();
    source.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(ReadError::TooLarge);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_public_limit_is_100_mb() {
        assert_eq!(MAX_FILE_SIZE, 100 * 1024 * 1024);
    }

    #[test]
    fn a_file_is_read_up_to_the_limit_and_not_beyond() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("a.xml");
        std::fs::write(&path, b"12345").unwrap();
        assert_eq!(read_with_limit(&path, 5).unwrap(), b"12345");
        assert!(matches!(
            read_with_limit(&path, 4),
            Err(ReadError::TooLarge)
        ));
        assert!(matches!(
            read_with_limit(&temp.path().join("no"), 5),
            Err(ReadError::Io(_))
        ));
    }

    #[test]
    fn the_limit_holds_whatever_the_declared_size() {
        assert_eq!(read_up_to(&b"12345"[..], 5).unwrap(), b"12345");
        assert!(matches!(
            read_up_to(io::repeat(b'x'), 1000),
            Err(ReadError::TooLarge)
        ));
    }
}
