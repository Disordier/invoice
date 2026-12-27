#!/usr/bin/env python3
"""Writes THIRD-PARTY-NOTICES.md, the licences of what the executables contain.

    (cd crates/app/ui && npm ci)
    python3 tools/third-party-notices.py --fetch   # downloads the crates
    python3 tools/third-party-notices.py           # writes the file
    python3 tools/third-party-notices.py --check   # is it up to date?

`--check` needs neither cargo nor npm: it compares the hash of the files that
say what is used with the one written in the notices.

It stops, writing nothing, at a licence that is not in ALLOWED: a component
under the GPL, the AGPL or the LGPL only must not be linked nor bundled.
"""

import functools
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
UI = ROOT / "crates/app/ui"
OUTPUT = ROOT / "THIRD-PARTY-NOTICES.md"
# What the release of the GStreamer plugin that the bundler embeds says of it.
PLUGIN = ROOT / "tools/bundled/gst-plugin-tauri"

# What decides which components there are, and how they are told.
INPUTS = [
    "Cargo.toml",
    "Cargo.lock",
    "crates/core/Cargo.toml",
    "crates/cli/Cargo.toml",
    "crates/app/Cargo.toml",
    "crates/app/ui/package.json",
    "crates/app/ui/package-lock.json",
    "tools/third-party-notices.py",
    "tools/licenses/WEBVIEW2-LOADER.txt",
    "tools/bundled/gst-plugin-tauri/Cargo.toml",
    "tools/bundled/gst-plugin-tauri/Cargo.lock",
    "tools/bundled/gst-plugin-tauri/LICENSE-MIT",
]

PACKAGES = ["invoice-app", "invoice-core", "invoice-cli"]
TARGETS = [
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
]

# In the order in which one is chosen among alternatives.
ALLOWED = [
    "MIT",
    "Apache-2.0",
    "BSD-3-Clause",
    "BSD-2-Clause",
    "Zlib",
    "Unicode-3.0",
    "MPL-2.0",
    "ISC",
    "0BSD",
    "MIT-0",
    "CC0-1.0",
    "Unlicense",
    "BSL-1.0",
    "OFL-1.1",
    "Apache-2.0 WITH LLVM-exception",
]

# The npm packages whose code, styles or fonts end up in `ui/dist`. Some are
# development dependencies: the build copies part of them into the bundle.
BUNDLED = [
    "@expo-google-fonts/arimo",
    "@tanstack/svelte-virtual",
    "@tanstack/virtual-core",
    "@tauri-apps/api",
    "@tauri-apps/plugin-dialog",
    "daisyui",
    "pdfjs-dist",
    "svelte",
    "tailwindcss",
    "vite",
]

# The version of `@tauri-apps/cli` whose bundler the files in PLUGIN are about.
# The plugin is embedded in the CLI, already compiled.
CLI_WITH_PLUGIN = "2.13.1"

# Crates published without the licence file of their repository: it is taken
# from another crate of the same one.
LICENCE_FROM = {"alloc-stdlib": "alloc-no-stdlib"}

# Crates whose own licence file holds their notice, to be given whole.
WHOLE = ("BSD-", "Zlib", "Unicode-", "ISC")


def fail(message):
    sys.exit(f"third-party-notices: {message}")


def read(path):
    text = Path(path).read_text(encoding="utf-8", errors="replace")
    return text.replace("\r\n", "\n").lstrip("\ufeff")


def inputs_hash():
    digest = hashlib.sha256()
    for name in INPUTS:
        digest.update(f"{name}\0{read(ROOT / name)}\0".encode())
    return digest.hexdigest()


def check():
    found = re.search(r"^<!-- inputs: ([0-9a-f]{64}) -->$", read(OUTPUT), re.M)
    if not found or found[1] != inputs_hash():
        fail(
            "the dependencies have changed: regenerate THIRD-PARTY-NOTICES.md "
            "with `python3 tools/third-party-notices.py`"
        )


def licences_of(expression, component):
    """Those under which the component is taken; stops if there is none."""
    # Cargo's old way of writing a choice.
    text = expression.replace("/", " OR ")
    tokens = re.findall(r"\(|\)|[^\s()]+", text)

    def either():
        choices = [both()]
        while tokens and tokens[0] == "OR":
            tokens.pop(0)
            choices.append(both())
        usable = [choice for choice in choices if choice is not None]
        rank = lambda choice: sorted(ALLOWED.index(name) for name in choice)
        return min(usable, key=rank) if usable else None

    def both():
        parts = [one()]
        while tokens and tokens[0] == "AND":
            tokens.pop(0)
            parts.append(one())
        if any(part is None for part in parts):
            return None
        return set().union(*parts)

    def one():
        token = tokens.pop(0)
        if token == "(":
            inner = either()
            tokens.pop(0)
            return inner
        if tokens and tokens[0] == "WITH":
            tokens.pop(0)
            token = f"{token} WITH {tokens.pop(0)}"
        return {token} if token in ALLOWED else None

    chosen = either() if tokens else None
    if chosen is None:
        fail(f"{component} has a licence that is not allowed: {expression!r}")
    return chosen


def copyright_lines(text):
    lines = []
    for line in text.split("\n"):
        line = line.strip().lstrip("/*#>- ").strip()
        if not re.match(r"(Portions )?(Copyright\b|©)", line):
            continue
        # The templates and the sentences of the licences themselves.
        if re.search(r"\[yyyy\]|\{yyyy\}|<year>|\bYEAR\b", line) or re.match(
            r"Copyright (notice|holder|owner|license|and |or |law|in |to )",
            line,
            re.I,
        ):
            continue
        lines.append(line.rstrip("."))
    return lines


def licence_files(folder):
    """The licence and notice files of a source tree, `vendor` folders apart:
    what is there is not compiled (see the check on libdbus-sys)."""
    found = []
    for path, folders, files in os.walk(folder):
        folders[:] = sorted(f for f in folders if f not in ("vendor", "target"))
        for name in sorted(files):
            if re.match(r"(?i)(licen[cs]e|copying|copyright|notice|unlicense)", name):
                if not name.endswith((".rs", ".json", ".sh")):
                    found.append(Path(path) / name)
    return found


@functools.cache
def cargo(*arguments, folder=ROOT):
    command = ["cargo", *arguments, "--locked", "--offline"]
    return subprocess.run(
        command, cwd=folder, check=True, capture_output=True, text=True
    ).stdout


def linked_crates(folder=ROOT, packages=PACKAGES, targets=TARGETS):
    """The metadata of the crates from outside that are linked, on any of the
    targets, into the packages of the project in the folder."""
    linked = set()
    for target in targets:
        selected = [part for name in packages for part in ("-p", name)]
        tree = cargo(
            "tree", *selected, "-e", "normal", "--target", target,
            "--prefix", "none", "-f", "{p}", folder=folder,
        )
        for line in tree.split("\n"):
            parts = line.split()
            if len(parts) >= 2:
                linked.add((parts[0], parts[1].lstrip("v")))
    metadata = json.loads(cargo("metadata", "--format-version", "1", folder=folder))
    for node in metadata["resolve"]["nodes"]:
        if "libdbus-sys" in node["id"] and "vendored" in node["features"]:
            fail("libdbus-sys now compiles the sources of D-Bus: list them")
    return sorted(
        (
            package
            for package in metadata["packages"]
            if package["source"] and (package["name"], package["version"]) in linked
        ),
        key=lambda package: (package["name"], package["version"]),
    )


def extra_notices(path, text):
    """The attributions that are not on a line of their own: that of an SPDX
    description, and that of a work from which the component is derived."""
    if path.suffix.lower() == ".spdx":
        found = re.findall(r"(?m)^PackageCopyrightText: *(\d.*)", text)
        return [f"Copyright {line.strip()}" for line in found]
    found = re.findall(
        r"(?m)^(This work is derived[^\n]*Copyright \(c\))\n([^\n]+)", text
    )
    return [f"{start} {end}".strip() for start, end in found]


def block(text):
    return f"```text\n{text.strip(chr(10))}\n```\n"


def crate_lines(crates, used, whole):
    """A line for each crate and one for each of those under the MPL; the texts
    to be given whole are added to `whole`."""
    out, mpl = [], []
    for crate in crates:
        name, version = crate["name"], crate["version"]
        folder = Path(crate["manifest_path"]).parent
        label = f"{name} {version}"
        expression = crate["license"] or ""
        licences = licences_of(expression, label)
        used.update(licences)
        lines, extra = [], []
        source = folder
        if name in LICENCE_FROM:
            if licence_files(folder):
                fail(f"{label} has a licence file now: remove it from LICENCE_FROM")
            sibling = next(c for c in crates if c["name"] == LICENCE_FROM[name])
            origin = ("repository", "authors")
            if any(crate[key] != sibling[key] for key in origin):
                fail(f"{label} and {sibling['name']} differ in repository or authors")
            source = Path(sibling["manifest_path"]).parent
        for path in licence_files(source):
            text = read(path)
            lines += copyright_lines(text)
            extra += extra_notices(path, text)
            notice = path.name.lower().startswith("notice")
            unicode = "unicode" in path.name.lower()
            # The texts of MIT and Apache-2.0 are given once for all.
            common = re.search(r"(?i)[-.](mit|apache)", path.name)
            own = any(l.startswith(WHOLE) for l in licences) and not common
            if notice or unicode or own:
                whole.setdefault(text.strip(), []).append(label)
        lines = list(dict.fromkeys(lines))
        if not lines and crate["authors"]:
            lines = ["autori: " + ", ".join(crate["authors"])]
        if not lines:
            lines = [f"autori: vedi {crate['repository'] or 'crates.io'}"]
        lines = list(dict.fromkeys(lines + extra))
        out.append(f"- **{label}** ({expression}). {'; '.join(lines)}")
        if "MPL-2.0" in licences:
            mpl.append(f"- {label}: <{crate['repository']}>")
    return out, mpl


def rust_section(crates, used, whole):
    out = [
        "## Componenti Rust\n",
        f"{len(crates)} crate, collegati nei programmi su almeno uno dei sistemi. "
        "Per ciascuno: nome, versione, licenza dichiarata e avvisi di copyright "
        "(dove il pacchetto non ne riporta, gli autori dichiarati). I sorgenti "
        "di ogni crate sono su `https://crates.io/crates/<nome>/<versione>`.\n",
        *(
            f"Il pacchetto {name} non contiene un file di licenza: il testo e la "
            f"riga di copyright qui riportati sono presi da {other}, dello stesso "
            "repository e autore.\n"
            for name, other in LICENCE_FROM.items()
        ),
    ]
    lines, mpl = crate_lines(crates, used, whole)
    out += lines
    out.append(
        "\n### Componenti sotto Mozilla Public License 2.0\n\n"
        "Sono usati senza modifiche. Il loro sorgente è disponibile ai seguenti "
        "indirizzi e su crates.io; il testo della licenza è più avanti.\n"
    )
    out += mpl
    for crate in crates:
        if crate["name"] == "libsqlite3-sys":
            folder = Path(crate["manifest_path"]).parent
            header = read(folder / "sqlite3/sqlite3.h")
            version = re.search(r'#define SQLITE_VERSION\s+"([^"]+)"', header)[1]
            out.append(
                f"\n## SQLite {version}\n\nCompilato dentro i programmi (tramite "
                "libsqlite3-sys). SQLite è di pubblico dominio: "
                "<https://www.sqlite.org/copyright.html>."
            )
    return out


def npm_section(used, whole):
    lock = json.loads(read(UI / "package-lock.json"))["packages"]
    direct = json.loads(read(UI / "package.json"))["dependencies"]
    missing = sorted(set(direct) - set(BUNDLED))
    if missing:
        fail(f"add to BUNDLED, or move to devDependencies: {', '.join(missing)}")
    out = [
        "## Pacchetti npm nell'interfaccia\n",
        "Solo quelli di cui codice, stili o caratteri sono dentro l'applicazione.\n",
    ]
    for name in BUNDLED:
        folder = UI / "node_modules" / name
        entry = lock[f"node_modules/{name}"]
        installed = json.loads(read(folder / "package.json"))["version"]
        if installed != entry["version"]:
            fail(f"{name} installed is not the version of the lock: run `npm ci`")
        label = f"{name} {entry['version']}"
        used.update(licences_of(entry["license"], label))
        lines = []
        for path in sorted(folder.iterdir()):
            upper = path.name.upper()
            if upper.startswith("LICENSE") and upper.endswith(".SPDX"):
                found = re.search(r"PackageCopyrightText: (.*)", read(path))
                lines += [f"Copyright {found[1]}"] if found else []
            elif upper.startswith(("LICENSE", "NOTICE")) and name != "vite":
                lines += copyright_lines(read(path))
            elif upper.startswith("LICENSE"):
                # The rest of the file is about what Vite itself contains.
                lines += copyright_lines(read(path))[:1]
        lines = list(dict.fromkeys(lines)) or ["avvisi nella sezione che segue"]
        out.append(f"- **{label}** ({entry['license']}). {'; '.join(lines)}")
    return out


def plugin_copy(temporary):
    """A project cargo can read, made of the files of the plugin."""
    folder = Path(temporary)
    manifest = read(PLUGIN / "Cargo.toml")
    name, version = (
        re.search(rf'(?m)^{key} = "([^"]+)"', manifest)[1]
        for key in ("name", "version")
    )
    # The release was made without bringing its own version up to date there.
    lock, found = re.subn(
        rf'(name = "{name}"\nversion = )"[^"]+"',
        rf'\g<1>"{version}"',
        read(PLUGIN / "Cargo.lock"),
    )
    if found != 1:
        fail(f"the lock of the plugin does not have {name} once")
    (folder / "Cargo.toml").write_text(manifest, encoding="utf-8")
    (folder / "Cargo.lock").write_text(lock, encoding="utf-8")
    (folder / "src").mkdir()
    (folder / "src/lib.rs").touch()
    return folder


def plugin_section(used, whole):
    """What the bundler puts in the .deb beyond what we build."""
    check_bundler_plugin()
    with tempfile.TemporaryDirectory() as temporary:
        folder = plugin_copy(temporary)
        metadata = json.loads(
            cargo("metadata", "--format-version", "1", folder=folder)
        )
        plugin = next(p for p in metadata["packages"] if not p["source"])
        crates = linked_crates(
            folder, [plugin["name"]], ["x86_64-unknown-linux-gnu"]
        )
        # Read while the copy is there: the crates themselves are in the registry.
        lines, mpl = crate_lines(crates, used, whole)
    used.update(licences_of(plugin["license"], plugin["name"]))
    label = f"{plugin['name']} {plugin['version']}"
    out = [
        "## Plugin GStreamer di Tauri (solo pacchetto Debian)\n",
        "`libgsttauriasset.so` è aggiunto al pacchetto `.deb`, già compilato, "
        "dallo strumento che lo crea (`@tauri-apps/cli`). L'applicazione non lo "
        "usa.\n",
        f"È **{label}** ({plugin['license']}), di "
        f"{', '.join(plugin['authors'])}: <{plugin['repository']}>, rilascio "
        f"`{plugin['name']}-v{plugin['version']}`. La sua licenza MIT:\n",
        block(read(PLUGIN / "LICENSE-MIT")),
        f"Vi sono collegati {len(crates)} crate, oltre alla libreria standard di "
        "Rust, elencati come i componenti Rust qui sopra.\n",
        *lines,
    ]
    if mpl:
        out += ["\nSotto Mozilla Public License 2.0, senza modifiche:\n", *mpl]
    return out


def fetch():
    """Downloads what generating needs and may not be in the registry."""
    subprocess.run(["cargo", "fetch", "--locked"], cwd=ROOT, check=True)
    with tempfile.TemporaryDirectory() as temporary:
        folder = plugin_copy(temporary)
        subprocess.run(["cargo", "fetch", "--locked"], cwd=folder, check=True)


def check_bundler_plugin():
    lock = json.loads(read(UI / "package-lock.json"))["packages"]
    if lock["node_modules/@tauri-apps/cli"]["version"] != CLI_WITH_PLUGIN:
        fail(
            "@tauri-apps/cli has changed: check the GStreamer plugin it puts in "
            f"the .deb, then {PLUGIN.relative_to(ROOT)} and CLI_WITH_PLUGIN"
        )


def bundled_parts(used):
    """What is inside the packages above, under notices of its own."""
    pdfjs = UI / "node_modules/pdfjs-dist"
    worker = read(pdfjs / "legacy/build/pdf.worker.min.mjs")
    core_js = re.search(r"© 2013[^\"'`]*reserved\.", worker)
    version = re.search(r'version:"(3\.\d+\.\d+)"', worker)
    if not core_js or not version or "BrotliDecode" not in read(
        pdfjs / "legacy/build/pdf.worker.mjs"
    ):
        fail("pdf.js does not contain what it did: check what it bundles now")
    used.update({"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "OFL-1.1"})
    out = [
        "## pdf.js\n",
        "Visualizzazione dei PDF. Copyright Mozilla Foundation, Apache-2.0 "
        "(testo più avanti). Contiene inoltre:\n",
        f"- **core-js {version[1]}** (MIT). {core_js[0]}",
        "- **decodificatore Brotli** (MIT). Copyright (c) 2009, 2010, 2013-2016 "
        "by the Brotli Authors",
        "- i decodificatori e la gestione del colore qui sotto, con le loro "
        "licenze per intero.\n",
    ]
    for title, name in [
        ("OpenJPEG (BSD-2-Clause)", "wasm/LICENSE_OPENJPEG"),
        ("OpenJPEG, adattamento di pdf.js", "wasm/LICENSE_PDFJS_OPENJPEG"),
        ("JBIG2 di PDFium (BSD-3-Clause)", "wasm/LICENSE_JBIG2"),
        ("JBIG2, adattamento di pdf.js", "wasm/LICENSE_PDFJS_JBIG2"),
        ("qcms (MIT)", "wasm/LICENSE_QCMS"),
        ("qcms, adattamento di pdf.js", "wasm/LICENSE_PDFJS_QCMS"),
    ]:
        out.append(f"### {title}\n\n{block(read(pdfjs / name))}")
    out.append(
        "## Caratteri Foxit\n\nSostituiscono i caratteri standard dei PDF "
        "(FoxitSerif, FoxitFixed, FoxitSymbol, FoxitDingbats), da PDFium.\n\n"
        + block(read(pdfjs / "standard_fonts/LICENSE_FOXIT"))
    )
    out.append(
        "## Carattere Arimo\n\nRegular, Italic, Bold e BoldItalic, dal pacchetto "
        "`@expo-google-fonts/arimo`. I caratteri LiberationSans distribuiti con "
        "pdf.js (GPL) non sono inclusi.\n\n"
        + block(read(UI / "node_modules/@expo-google-fonts/arimo/LICENSE_FONT"))
    )
    return out


PLATFORM = """## Libreria standard di Rust

Collegata in tutti i programmi. Copyright The Rust Project Contributors, MIT
oppure Apache-2.0: <https://github.com/rust-lang/rust>.

## Caricatore di Microsoft Edge WebView2 (solo Windows)

`WebView2LoaderStatic.lib`, dal Microsoft.Web.WebView2 SDK, è collegato nel
programma per Windows.

{webview2}
## Librerie di sistema usate ma non distribuite

Su Linux l'applicazione si collega dinamicamente alle librerie del sistema:
WebKitGTK 4.1 e JavaScriptCoreGTK (LGPL-2.1-or-later e BSD), GTK 3, GDK, ATK,
GLib, Pango, Cairo, GdkPixbuf e libsoup 3 (LGPL, per Cairo anche MPL), D-Bus
(AFL-2.1 oppure GPL-2.0-or-later); il plugin GStreamer di Tauri usa GStreamer
(LGPL).
Non fanno parte di quanto distribuiamo:
le fornisce e le aggiorna il sistema, e si possono sostituire.

Su Windows l'interfaccia usa il runtime WebView2 di Microsoft, su macOS il
WebKit del sistema; nessuno dei due è distribuito con l'applicazione.
"""


def generate():
    used = {"MIT", "Apache-2.0"}
    whole = {}
    rust = rust_section(linked_crates(), used, whole)
    npm = npm_section(used, whole)
    parts = bundled_parts(used)
    plugin = plugin_section(used, whole)

    mit = read(ROOT / "LICENSE-MIT")
    mit = re.sub(r"\nCopyright \(c\) [^\n]*\n", "", mit)
    out = [
        "# Licenze di terze parti",
        "<!-- Generato da tools/third-party-notices.py: non modificare a mano. -->",
        f"<!-- inputs: {inputs_hash()} -->\n",
        "Componenti di altri autori contenuti nell'applicazione e nel programma "
        "a riga di comando, con le loro licenze.\n",
        "## Questa applicazione\n",
        "Copyright (c) 2026 invoice contributors. A scelta, sotto licenza MIT "
        "oppure Apache-2.0 (testi più avanti).\n",
        *rust,
        "",
        *npm,
        "",
        *parts,
        PLATFORM.format(
            webview2=block(read(ROOT / "tools/licenses/WEBVIEW2-LOADER.txt"))
        ),
        *plugin,
        "",
        "## Avvisi e licenze riportati per intero\n",
    ]
    for text, names in sorted(whole.items(), key=lambda item: item[1]):
        out.append(f"### {', '.join(dict.fromkeys(names))}\n\n{block(text)}")

    mpl = read(licence_files(crate_folder("cssparser"))[0])
    # BSD, Zlib, Unicode and the others come with the component they are of.
    out += [
        "## Testi delle licenze\n",
        f"### MIT\n\n{block(mit)}",
        f"### Apache-2.0\n\n{block(read(ROOT / 'LICENSE-APACHE'))}",
        f"### MPL-2.0\n\n{block(mpl)}",
    ]
    OUTPUT.write_text("\n".join(out).rstrip() + "\n", encoding="utf-8", newline="\n")


def crate_folder(name):
    metadata = json.loads(cargo("metadata", "--format-version", "1"))
    return next(
        Path(package["manifest_path"]).parent
        for package in metadata["packages"]
        if package["name"] == name
    )


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        check()
    elif sys.argv[1:] == ["--fetch"]:
        fetch()
    elif not sys.argv[1:]:
        generate()
    else:
        fail("usage: third-party-notices.py [--check | --fetch]")
