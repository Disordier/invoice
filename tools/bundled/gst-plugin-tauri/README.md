# gst-plugin-tauri 0.0.2

`Cargo.toml`, `Cargo.lock` and `LICENSE-MIT`, unchanged, of the release
`gst-plugin-tauri-v0.0.2` of
<https://github.com/tauri-apps/tauri-gstreamer-plugin>.

The bundler of `@tauri-apps/cli` 2.13.1 embeds the plugin built from that
release (`libgsttauriasset.so`) and puts it in every `.deb`: see
`crates/tauri-bundler/src/bundle/linux/gst-plugin/README.md` in
<https://github.com/tauri-apps/tauri>.

`tools/third-party-notices.py` makes the plugin's part of
`THIRD-PARTY-NOTICES.md` from these files. Nothing here is compiled. The lock
file of the release still gives the version 0.0.1 to the plugin itself; the tool
corrects it in the temporary copy that cargo reads.

When the version of `@tauri-apps/cli` changes, look at which release its bundler
embeds, replace these files and change `CLI_WITH_PLUGIN` in the tool.
