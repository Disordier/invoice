//! Where the databases are kept unless the user says otherwise: the index of
//! each working folder and the store of the application.

use std::fs::{self, DirBuilder};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use etcetera::base_strategy::{BaseStrategy, choose_native_strategy};
use sha2::{Digest, Sha256};

use crate::index::IndexError;
use crate::store::StoreError;

/// The default database of `folder`: one for each folder, however its path is
/// written, in the application folder among the user's data. That folder is
/// created, readable by the user alone on Unix, when it does not exist.
///
/// On Windows it is under the local application data, which does not follow the
/// user to other computers.
pub fn default_index_path(folder: &Path) -> Result<PathBuf, IndexError> {
    let data = data_dir().map_err(IndexError::DataFolder)?;
    index_path_in(&data, folder)
}

/// The database of [`Store`](crate::Store), in the same folder as the default
/// indexes, which is created like for them.
pub fn default_store_path() -> Result<PathBuf, StoreError> {
    let data = data_dir().map_err(StoreError::DataFolder)?;
    store_path_in(&data).map_err(StoreError::DataFolder)
}

/// The data of the user's applications.
fn data_dir() -> io::Result<PathBuf> {
    let dirs = choose_native_strategy().map_err(|_| io::Error::from(ErrorKind::NotFound))?;
    // `etcetera` calls the local application data of Windows the cache.
    Ok(if cfg!(windows) {
        dirs.cache_dir()
    } else {
        dirs.data_dir()
    })
}

fn index_path_in(data_dir: &Path, folder: &Path) -> Result<PathBuf, IndexError> {
    // First, so that nothing is created for a mistyped folder.
    let canonical = fs::canonicalize(folder).map_err(IndexError::Folder)?;
    let digest = Sha256::digest(canonical.as_os_str().as_encoded_bytes());
    let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();

    let application = application_folder(data_dir).map_err(IndexError::DataFolder)?;
    Ok(application.join(format!("index-{hex}.sqlite")))
}

fn store_path_in(data_dir: &Path) -> io::Result<PathBuf> {
    Ok(application_folder(data_dir)?.join("app.sqlite"))
}

/// The folder of this application inside `data_dir`, created if missing,
/// leaving alone what already exists.
fn application_folder(data_dir: &Path) -> io::Result<PathBuf> {
    let application = data_dir.join("invoice");
    fs::create_dir_all(data_dir)?;
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(&application) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => Err(error),
        _ => Ok(application),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;

    fn folders(temp: &Path) -> (PathBuf, PathBuf) {
        let (one, two) = (temp.join("uno"), temp.join("due"));
        fs::create_dir(&one).unwrap();
        fs::create_dir(&two).unwrap();
        (one, two)
    }

    #[test]
    fn each_folder_has_its_own_index() {
        let temp = tempdir().unwrap();
        let (one, two) = folders(temp.path());
        let data = temp.path().join("dati/utente");

        let first = index_path_in(&data, &one).unwrap();
        assert_eq!(first.parent().unwrap(), data.join("invoice"));
        assert!(first.parent().unwrap().is_dir());
        assert_eq!(first.extension().unwrap(), "sqlite");
        assert_eq!(index_path_in(&data, &two.join("../uno")).unwrap(), first);
        assert_ne!(index_path_in(&data, &two).unwrap(), first);
    }

    #[test]
    fn the_store_is_beside_the_indexes() {
        let temp = tempdir().unwrap();
        let (one, _) = folders(temp.path());
        let data = temp.path().join("dati/utente");

        let store = store_path_in(&data).unwrap();
        assert_eq!(store, data.join("invoice").join("app.sqlite"));
        assert!(store.parent().unwrap().is_dir());
        let index = index_path_in(&data, &one).unwrap();
        assert_eq!(index.parent(), store.parent());
    }

    #[test]
    fn a_missing_folder_is_a_message() {
        let temp = tempdir().unwrap();
        let data = temp.path().join("dati");
        let error = index_path_in(&data, &temp.path().join("no")).unwrap_err();
        assert_eq!(error.to_string(), "la cartella di lavoro non è leggibile");
        assert!(!data.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_new_application_folder_is_private_and_an_old_one_is_left_alone() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempdir().unwrap();
        let (one, _) = folders(temp.path());
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;

        let new = index_path_in(&temp.path().join("nuovi"), &one).unwrap();
        assert_eq!(mode(new.parent().unwrap()), 0o700);

        let old = temp.path().join("vecchi");
        fs::create_dir_all(old.join("invoice")).unwrap();
        fs::set_permissions(old.join("invoice"), fs::Permissions::from_mode(0o750)).unwrap();
        index_path_in(&old, &one).unwrap();
        assert_eq!(mode(&old.join("invoice")), 0o750);
    }
}
