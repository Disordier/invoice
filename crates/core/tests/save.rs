use std::fs;
use std::path::Path;

use invoice_core::write_new_file;
use tempfile::tempdir;

/// Writes the same name twice and returns the two names used.
fn twice(name: &str) -> (String, String) {
    let temp = tempdir().unwrap();
    let write = |bytes: &[u8]| {
        let path = write_new_file(temp.path(), name, bytes).unwrap();
        assert_eq!(path.parent(), Some(temp.path()));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        path.file_name().unwrap().to_str().unwrap().to_owned()
    };
    let first = write(b"uno");
    let second = write(b"due");
    assert_eq!(fs::read(temp.path().join(&first)).unwrap(), b"uno");
    (first, second)
}

#[test]
fn nothing_else_is_left_in_the_folder() {
    let temp = tempdir().unwrap();
    for _ in 0..3 {
        write_new_file(temp.path(), "a.xml", b"x").unwrap();
    }
    let mut names: Vec<_> = fs::read_dir(temp.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["a (2).xml", "a (3).xml", "a.xml"]);
}

#[test]
fn many_at_once_do_not_overwrite_one_another() {
    let temp = tempdir().unwrap();
    std::thread::scope(|scope| {
        for n in 0..8_u8 {
            let dir = temp.path();
            scope.spawn(move || {
                for _ in 0..10 {
                    let path = write_new_file(dir, "a.xml", &[n; 100]).unwrap();
                    assert_eq!(fs::read(path).unwrap(), [n; 100]);
                }
            });
        }
    });
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 80);
}

fn within_the_cap(name: &str) -> bool {
    name.chars().count() <= 150 && name.len() <= 255
}

#[test]
fn a_dot_followed_by_words_is_not_an_extension() {
    let (first, second) = twice("Dott. Rossi nota");
    assert_eq!(first, "Dott. Rossi nota");
    assert_eq!(second, "Dott. Rossi nota (2)");
}

#[test]
fn the_number_goes_before_the_extension() {
    assert_eq!(twice("a.pdf"), ("a.pdf".into(), "a (2).pdf".into()));
    assert_eq!(twice("a.b.pdf").1, "a.b (2).pdf");
    assert_eq!(twice("senza").1, "senza (2)");
}

#[test]
fn a_copy_of_a_name_at_the_cap_still_fits() {
    for name in [
        format!("{}.pdf", "a".repeat(146)),
        format!("{}.pdf", "è".repeat(125)),
        "a".repeat(150),
    ] {
        let (first, second) = twice(&name);
        assert_eq!(first, name);
        assert!(within_the_cap(&second), "{second}");
        assert_eq!(second.ends_with(" (2).pdf"), name.ends_with(".pdf"));
        assert!(second.contains(" (2)"), "{second}");
    }
}

#[test]
fn a_very_long_pseudo_extension_is_part_of_the_name() {
    let (first, second) = twice(&format!("a.{}", "x".repeat(300)));
    assert!(within_the_cap(&first) && within_the_cap(&second));
    assert!(second.ends_with("x (2)"), "{second}");
}

#[test]
fn the_name_is_made_safe() {
    let temp = tempdir().unwrap();
    let inside = temp.path().join("dentro");
    fs::create_dir(&inside).unwrap();
    let path = write_new_file(&inside, "../../evil.sh", b"x").unwrap();
    assert_eq!(path, inside.join("evil.sh"));
}

#[test]
fn a_folder_with_the_name_is_stepped_over() {
    let temp = tempdir().unwrap();
    fs::create_dir(temp.path().join("nota.txt")).unwrap();
    let path = write_new_file(temp.path(), "nota.txt", b"x").unwrap();
    assert_eq!(path, temp.path().join("nota (2).txt"));
}

#[test]
fn a_missing_folder_is_an_error() {
    let temp = tempdir().unwrap();
    assert!(write_new_file(&temp.path().join("no"), "a.txt", b"x").is_err());
    assert!(!Path::new(&temp.path().join("no")).exists());
}

#[cfg(unix)]
#[test]
fn a_dangling_symlink_is_never_followed() {
    let temp = tempdir().unwrap();
    let outside = temp.path().join("fuori");
    let inside = temp.path().join("dentro");
    fs::create_dir(&inside).unwrap();
    std::os::unix::fs::symlink(&outside, inside.join("nota.txt")).unwrap();
    let path = write_new_file(&inside, "nota.txt", b"x").unwrap();
    assert_eq!(path, inside.join("nota (2).txt"));
    assert!(!outside.exists());
}
