use std::io;

use invoice_core::pec::{PecError, SecretError};
use invoice_core::{AttachmentError, IndexError, RenderError, StoreError, UnwrapError};
use serde::Serialize;

/// Why a command failed.
#[derive(Debug, Clone, Serialize)]
pub struct AppError {
    /// For the interface, to tell the cases apart.
    pub code: &'static str,
    /// For the user, in Italian. It never quotes an invoice.
    pub message: String,
}

impl AppError {
    pub fn new(code: &'static str, message: impl Into<String>) -> AppError {
        AppError {
            code,
            message: message.into(),
        }
    }
}

/// Most messages of the engine begin in lower case, to follow a prefix, and have
/// no full stop.
fn sentence(error: &impl ToString) -> String {
    let text = error.to_string();
    let text = text.strip_suffix('.').unwrap_or(&text);
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    format!("{}{}.", first.unwrap_or_default(), chars.as_str())
}

impl From<IndexError> for AppError {
    fn from(error: IndexError) -> AppError {
        let code = match error {
            IndexError::Database(_) | IndexError::NotAnIndex | IndexError::InUse => "indice",
            IndexError::Folder(_) => "cartella",
            IndexError::DataFolder(_) => "cartella_dati",
            IndexError::OtherFolder { .. } => "altra_cartella",
        };
        AppError::new(code, sentence(&error))
    }
}

impl From<StoreError> for AppError {
    fn from(error: StoreError) -> AppError {
        let code = match error {
            StoreError::Database(_) | StoreError::NotAStore => "impostazioni",
            StoreError::DataFolder(_) => "cartella_dati",
            StoreError::Invalid(_) => "foglio_non_valido",
            StoreError::TooLarge => "foglio_troppo_grande",
            StoreError::Duplicate(_) => "foglio_gia_importato",
            StoreError::DuplicateMailbox(_) => "casella_doppia",
            StoreError::InvalidMailbox(_) => "casella_non_valida",
            StoreError::NoSuchMailbox => "casella_assente",
        };
        AppError::new(code, sentence(&error))
    }
}

impl From<PecError> for AppError {
    fn from(error: PecError) -> AppError {
        let code = match error {
            PecError::Connection => "pec_connessione",
            PecError::Certificate => "pec_certificato",
            PecError::Login => "pec_accesso",
            PecError::Unavailable => "pec_non_disponibile",
            PecError::Folder => "pec_cartella",
            PecError::DownloadFolder => "pec_cartella_di_lavoro",
            PecError::Keychain(error) => return error.into(),
            PecError::Protocol | PecError::Store(_) | PecError::Index(_) | PecError::Io(_) => "pec",
        };
        AppError::new(code, sentence(&error))
    }
}

impl From<SecretError> for AppError {
    fn from(error: SecretError) -> AppError {
        let mut message = sentence(&error);
        // The engine does not notice a service that starts after the first use.
        if error == SecretError::Unavailable {
            message.push_str(
                " Se il servizio delle password del sistema è stato avviato dopo l'app, \
                 può essere necessario riavviarla.",
            );
        }
        AppError::new("pec_portachiavi", message)
    }
}

impl From<UnwrapError> for AppError {
    fn from(error: UnwrapError) -> AppError {
        // Unlike the others, it is already a sentence.
        AppError::new("fattura", error.to_string())
    }
}

impl From<RenderError> for AppError {
    fn from(error: RenderError) -> AppError {
        let code = match error {
            RenderError::Stylesheet(_) => "foglio",
            RenderError::Transform(_)
            | RenderError::TooLarge
            | RenderError::TooSlow
            | RenderError::Unavailable
            | RenderError::Cancelled => "trasformazione",
            RenderError::Parse(_) => "fattura",
        };
        AppError::new(code, sentence(&error))
    }
}

impl From<AttachmentError> for AppError {
    fn from(error: AttachmentError) -> AppError {
        match error {
            AttachmentError::NotFound => {
                AppError::new("allegato_assente", "L'allegato non esiste.")
            }
            AttachmentError::TooLarge => AppError::new(
                "troppo_grande",
                "L'allegato supera i 50 MB: si può solo esportare.",
            ),
            AttachmentError::Decode(_) => AppError::new("allegato", sentence(&error)),
            AttachmentError::Parse(_) => AppError::new("fattura", sentence(&error)),
        }
    }
}

impl From<io::Error> for AppError {
    /// The text of the error is not shown: it is in the language of the system
    /// and can hold anything.
    fn from(error: io::Error) -> AppError {
        let message = match error.kind() {
            io::ErrorKind::NotFound => "Il file o la cartella non esiste.",
            io::ErrorKind::PermissionDenied => "Accesso al file o alla cartella negato.",
            io::ErrorKind::AlreadyExists => "Esiste già un file con questo nome.",
            io::ErrorKind::StorageFull => "Lo spazio su disco è esaurito.",
            _ => "Errore di lettura o scrittura di un file.",
        };
        AppError::new("file", message)
    }
}
