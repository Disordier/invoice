//! From a file on disk to the invoice files in it: the file itself or, if it
//! is an email message, those attached to it.

use crate::email::{EmailError, EmailFile, has_extension};
use crate::msg::email_files;

/// Extensions of the files that are read as email messages.
const EMAIL_EXTENSIONS: [&str; 2] = ["eml", "msg"];

/// A content that was looked for in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Of the attached file, if the content is inside a message.
    pub file_name: String,
    pub bytes: Vec<u8>,
    pub inside_email: bool,
}

/// Whether a file with this name is read as an email message.
pub fn is_email_name(file_name: &str) -> bool {
    has_extension(file_name, &EMAIL_EXTENSIONS)
}

/// The content with that hash in a file read from disk: the file itself, or
/// one attached to it.
pub fn find_content(file_name: &str, bytes: Vec<u8>, content_hash: &str) -> Option<Found> {
    let is_wanted = |bytes: &[u8]| crate::content_hash(bytes) == content_hash;
    if is_wanted(&bytes) {
        return Some(Found {
            file_name: file_name.to_owned(),
            bytes,
            inside_email: false,
        });
    }
    if !is_email_name(file_name) {
        return None;
    }
    let files = email_files(&bytes).ok()?;
    let file = files.into_iter().find(|file| is_wanted(&file.bytes))?;
    Some(Found {
        file_name: file.name,
        bytes: file.bytes,
        inside_email: true,
    })
}

/// The files that may be invoices in a file of any kind: itself, or those
/// attached to it if it is a message. As with [`email_files`], whether they are
/// is for the caller to tell.
pub fn invoice_files(file_name: &str, bytes: Vec<u8>) -> Result<Vec<EmailFile>, EmailError> {
    if is_email_name(file_name) {
        return email_files(&bytes);
    }
    Ok(vec![EmailFile {
        name: file_name.to_owned(),
        bytes,
        from_pec: false,
    }])
}
