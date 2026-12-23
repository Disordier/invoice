use std::path::Path;

fn main() {
    // The executable contains the built interface, so it follows its changes.
    println!("cargo::rerun-if-changed=ui/dist");
    if !tauri_build::is_dev() && !Path::new("ui/dist/index.html").exists() {
        println!(
            "cargo::error=the interface is not built: run `npm ci` and `npm run build` in crates/app/ui"
        );
        return;
    }
    tauri_build::build();
}
