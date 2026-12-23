use std::process::Command;

#[test]
fn version_flag_prints_name_and_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_invoice"))
        .arg("--version")
        .output()
        .expect("failed to run the invoice binary");

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("invoice {}\n", env!("CARGO_PKG_VERSION"))
    );
}
