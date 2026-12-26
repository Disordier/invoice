# Fase 4 — Pacchetti e rilasci: piano di lavoro

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Installable packages of the app for Windows, macOS and Linux, plus the command line, published as GitHub releases from a version tag; no automatic updates.

**Architecture:** Tauri's bundler builds the installers on the three standard GitHub runners. A `release` workflow, started by a tag `v*`, repeats every check, builds, and creates a **draft** release that a person publishes. The app gains only a link to the releases page. The checks (`ci.yml`) run again at every push and pull request on the three systems.

**Tech Stack:** Rust workspace (`invoice-core`, `invoice-cli`, `invoice-app` on Tauri 2.13), `@tauri-apps/cli` 2.13.1 (already in `crates/app/ui/node_modules`), GitHub Actions, `gh`, Python 3 and POSIX shell for the release tools.

**Spec:** `docs/superpowers/specs/2026-12-25-fase-4-pacchetti-e-rilasci-design.md` (binding); general design `docs/superpowers/specs/2026-12-23-visualizzatore-fatture-design.md`.

## Global Constraints

- No automatic updates in any form: no update check, no updater plugin, no update key, no network request made by the app on its own. The only new outward action is opening the releases page in the browser when the user asks.
- No reference to the original program or its vendor anywhere (code, docs, commit messages, release text). Code is written from scratch.
- Real invoices in `.fatture/` never enter the repository, logs, packages, screenshots; never print their content or names. Never read `.files/`.
- No new npm package (the registry is not reachable on the development machine). `package-lock.json` does not change.
- Every new Rust dependency goes into `THIRD-PARTY-NOTICES.md` (`tools/third-party-notices.py`), permissive licence only; after changing that file run `npx vitest --clearCache` in `crates/app/ui`.
- GitHub Actions: standard runners only (`ubuntu-*`, `windows-*`, `macos-*`), no larger or paid runner. No secret is ever echoed; no private key, password or certificate in the repository or in logs.
- Product name `Fatture`, identifier `io.github.disordier.invoice`, licence `MIT OR Apache-2.0`: unchanged.
- Data stay where they are (`crates/core/src/location.rs`, folder `invoice`; keychain service `invoice-pec`). No installer or uninstaller step touches them.
- Version: only `version` under `[workspace.package]` in `Cargo.toml`. `tauri.conf.json` gets no `version` key.
- Releases page address, exact: `https://github.com/Disordier/invoice/releases`.
- User-facing text in Italian, plain; code comments and commit messages in English, as in the repository.
- Each task on its own branch from `main`; temporary files deleted at the end unless a later task needs them. Stage by explicit path or `git add -u`, never `git add -A` (sandbox placeholder files such as `.bashrc`, `.mcp.json`, `.idea` must never be staged, deleted or ignored).
- Commit trailers: `Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>` and `Claude-Session: https://claude.ai/code/session_016b1vHq2ZVWd1tWrTVTAMFR`; author e-mail `Disordier@users.noreply.github.com`.
- Local checks before every commit that touches code: `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; in `crates/app/ui`: `npm run check`, `npx vitest run`, `npm run build`. Cargo needs `export CARGO_HOME=$TMPDIR/cargo-home`.
- Pushing a task branch to `origin` and reading its Action runs with `gh` is allowed in this phase (Tasks 1, 4, 6 need it); these commands need the sandbox off. Pushing to `main`, pushing tags and publishing a release are done only by the controller, each after the user's yes.

## Review Focus

1. **A tag that does not match the version** (`v0.1.1` with `0.1.0` in `Cargo.toml`, or `v0.1.0` on an `-rc` version): the workflow must stop before building anything. Test in Task 4 (`tools/release-check.sh`).
2. **A release without Apple secrets**: the macOS job must still produce an ad-hoc signed `.dmg`, and the release text must say "non firmati". Test in Task 4 (`tools/release-notes.py`) and seen in Task 6.
3. **Installing over an older version / uninstalling**: settings, index, mailboxes and passwords survive. Cannot be tested automatically: manual checklist written in Task 5, run by the user on the `rc`.
4. **The renderer child inside a package** (the executable restarts itself with `--invoice-renderer`): must work from an AppImage, from `/usr/bin` (`.deb`), from a `.app` and from the NSIS install folder. Task 2 tests `.deb` locally; the others are on the manual checklist.
5. **A failed job in the release workflow**: no partial release may appear; the draft is created only after every build job has succeeded. Stated in Task 4, checked by reading the workflow's `needs`.

---

### Task 1: Checks on every push, on the three systems; phase 3 green on Windows and macOS

**Files:**
- Modify: `.github/workflows/ci.yml`
- Modify: whatever source or test file fails on Windows or macOS (unknown until the first run)
- Modify: `README.md` (section on where the tests have run), `docs/decisions/xslt-engine.md` only if its "Verifica sui tre sistemi" text becomes false

**Interfaces:**
- Produces: `ci.yml` usable by other workflows through `workflow_call` (Task 4 calls it). Jobs keep their names: `test`, `app`, `notices`, `load`.

- [ ] **Step 1: Change the triggers of `ci.yml`**

`on:` becomes: `push` to `main`, `pull_request`, `workflow_dispatch` (no inputs), `workflow_call`. The `systems` input and the `fromJSON(...)` expressions go away: both matrices are always `[ubuntu-latest, windows-latest, macos-latest]`. Keep `concurrency`, `fail-fast: false`, the upload of the bare executable. Rewrite the comment at the top (the minutes are free on a public repository). Add `permissions: contents: read` at the top level.

- [ ] **Step 2: Push the branch and open a draft pull request**

Run: `git push -u origin <branch>` then `gh pr create --draft --title "CI on the three systems" --body "Phase 4, task 1."`
Expected: one run of `CI` starts for the pull request.

- [ ] **Step 3: Read the run and fix what fails**

Run: `gh run watch <id> --exit-status`, then `gh run view <id> --log-failed` for each failed job.
For every failure: find the cause (superpowers:systematic-debugging), fix the code when the code is wrong for that system, fix the test when the test assumed Linux. A test may be excluded on one system (`#[cfg(...)]`) only when what it checks cannot exist there, with a comment saying why. Never weaken an assertion to make it pass. Each fix is its own commit. Repeat until the run is green on the three systems.

If a failure needs a behaviour change the spec does not cover, stop and report it (status DONE_WITH_CONCERNS) instead of deciding.

- [ ] **Step 4: Update the README**

The paragraph that says phase 3 was tested only on Linux now says what ran where, from the green run. The manual checklist "Cosa non è stato provato" stays.

- [ ] **Step 5: Local checks and commit**

Run the local checks of Global Constraints. Expected: all green, same test counts as before plus any new test.
Leave the pull request open as draft; report its number and the id of the green run. The controller merges.

---

### Task 2: Bundle configuration

**Files:**
- Modify: `crates/app/tauri.conf.json`
- Create: `crates/app/tests/bundle.rs`
- Possibly modify: `crates/app/Cargo.toml` (only metadata)

**Interfaces:**
- Produces: `npx tauri build` (run in `crates/app/ui`, config at `../tauri.conf.json`) builds the bundles of the current system under `target/release/bundle/` (or `target/<triple>/release/bundle/` with `--target`). Task 4 relies on the targets below.

- [ ] **Step 1: Write the failing test `crates/app/tests/bundle.rs`**

It reads `tauri.conf.json` as JSON (path from `CARGO_MANIFEST_DIR`) and asserts:

```rust
#[test] fn the_bundle_is_on_with_the_agreed_targets()   // bundle.active == true; bundle.targets == ["nsis","dmg","app","appimage","deb"] as a set
#[test] fn name_and_identifier_do_not_change()          // productName == "Fatture"; identifier == "io.github.disordier.invoice"
#[test] fn the_version_has_one_source()                 // no top-level "version" key
#[test] fn the_licences_travel_with_the_package()       // bundle.resources maps LICENSE-MIT, LICENSE-APACHE, THIRD-PARTY-NOTICES.md
#[test] fn windows_installs_for_the_user()              // bundle.windows.nsis.installMode == "currentUser"; webviewInstallMode.type == "downloadBootstrapper"
#[test] fn macos_is_signed_ad_hoc_without_a_certificate() // bundle.macOS.signingIdentity == "-"; minimumSystemVersion == "11.0"
#[test] fn no_updater_is_configured()                   // no "plugins.updater" key; bundle.createUpdaterArtifacts absent or false
```

- [ ] **Step 2: Run it** — `cargo test -p invoice-app --test bundle` — Expected: FAIL (bundle inactive).

- [ ] **Step 3: Fill `tauri.conf.json`**

Values the test pins, plus: `bundle.publisher` "Disordier", `shortDescription` "Visualizzatore di fatture elettroniche FatturaPA", `category` "Finance", `copyright` with the licence, `bundle.linux.deb.depends` left to Tauri's defaults, NSIS `languages: ["Italian"]`. Check every key name against the schema `crates/app/ui/node_modules/@tauri-apps/cli/config.schema.json` (authoritative for 2.13.1): if a name in this plan differs from the schema, the schema wins and the test follows it.

- [ ] **Step 4: Run the test** — Expected: PASS.

- [ ] **Step 5: Build the `.deb` locally and try it**

Run: in `crates/app/ui`, `npx tauri build --config ../tauri.conf.json --bundles deb` (adjust to how the CLI finds the config from that folder).
Expected: a `.deb` under `target/release/bundle/deb/`. Then, without installing: `dpkg-deb -c <file>` lists the executable, the three licence files, the desktop entry and the icon; `dpkg-deb -f <file> Version` equals the workspace version. Extract with `dpkg-deb -x` into `$TMPDIR` and run the extracted executable with `--invoice-renderer` closed stdin: it must exit at once without opening a window (the child path works from an installed layout).
AppImage needs tools downloaded at build time: try `--bundles appimage`; if the sandbox blocks it, say so in the report (Task 4 builds it on the runner).

- [ ] **Step 6: Local checks, delete the built bundles, commit.**

---

### Task 3: "Versioni e novità" in the app

**Files:**
- Modify: `crates/app/src/backend/mod.rs` (constant), `crates/app/src/commands.rs`, `crates/app/src/lib.rs` (register)
- Modify: `crates/app/ui/src/lib/api.ts`, `crates/app/ui/src/lib/mock.ts`, `crates/app/ui/src/lib/types.ts` if the `Api` type lives there
- Modify: `crates/app/ui/src/components/AboutDialog.svelte`
- Test: `crates/app/tests/skeleton.rs` (or the file that holds the command-list test), `crates/app/ui/src/components/Info.test.ts`, `crates/app/ui/src/lib/api.test.ts`

**Interfaces:**
- Produces: Rust `pub const RELEASES_URL: &str = "https://github.com/Disordier/invoice/releases";` in `backend`; command `open_releases() -> Result<()>` with no argument, which calls `tauri_plugin_opener::open_url(RELEASES_URL, None::<&str>)`; UI `api.openReleases(): Promise<void>`.

The command takes no argument on purpose: the interface cannot make the app open any other address.

- [ ] **Step 1: Failing tests**

```rust
#[test] fn the_releases_address_is_the_agreed_one() { assert_eq!(backend::RELEASES_URL, "https://github.com/Disordier/invoice/releases"); }
```
```ts
// Info.test.ts
it('opens the releases page from "Versioni e novità"')   // click the button → api.openReleases called once, with no argument
it('says a failure to open the browser')                  // api.openReleases rejects → role="alert" with the error's message
// api.test.ts
it('open_releases is called without arguments')
```
Also extend the existing test that lists the registered commands, if there is one, with `open_releases`.

- [ ] **Step 2: Run** — `cargo test -p invoice-app` and `npx vitest run src/components/Info.test.ts src/lib/api.test.ts` — Expected: FAIL.

- [ ] **Step 3: Implement.** In `AboutDialog.svelte` a button `Versioni e novità` (class `btn btn-sm`, next to "Licenze di terze parti"), with the sentence under the version list: «Per passare a una versione nuova, scaricatela da questa pagina e installatela sopra quella presente.» The capability file does not change: the opener is called from Rust.

- [ ] **Step 4: Run the tests** — Expected: PASS. **Step 5:** local checks, commit.

---

### Task 4: The release workflow and its tools

**Files:**
- Create: `.github/workflows/release.yml`
- Create: `tools/release-check.sh`, `tools/release-notes.py`, `tools/tests/release.sh` (the tests of both)
- Modify: `.github/workflows/ci.yml` only if `workflow_call` needs an adjustment

**Interfaces:**
- Consumes: `ci.yml` through `workflow_call` (Task 1); the bundle targets (Task 2).
- Produces:
  - `tools/release-check.sh <tag>`: exit 0 and prints the version when `<tag>` is `v` + the workspace version; otherwise exit 1 with one line on stderr naming both. Reads the version from `Cargo.toml` (`[workspace.package]`), no cargo needed.
  - `tools/release-notes.py --version <v> --signed-macos <yes|no> --signed-windows <yes|no>`: prints the release text (Markdown, Italian) on stdout.
  - Release assets, exact names (`<v>` = version without `v`):
    `Fatture_<v>_windows_x64-setup.exe`, `Fatture_<v>_macos_universal.dmg`, `Fatture_<v>_linux_x64.AppImage`, `Fatture_<v>_linux_x64.deb`, `invoice_<v>_windows_x64.zip`, `invoice_<v>_macos_universal.tar.gz`, `invoice_<v>_linux_x64.tar.gz`, `SHA256SUMS.txt`.

- [ ] **Step 1: Failing tests in `tools/tests/release.sh`** (plain shell, exit 1 at the first failure; works on a temporary copy of `Cargo.toml` passed through an environment variable `CARGO_TOML` that only the script reads)

Cases for `release-check.sh`: `v0.1.0` with `0.1.0` → 0; `v0.1.1` with `0.1.0` → 1; `0.1.0` (no `v`) → 1; `v0.1.0-rc.1` with `0.1.0-rc.1` → 0; `v0.1.0` with `0.1.0-rc.1` → 1; empty argument → 1.
Cases for `release-notes.py`: with `no no` the first paragraph contains «I pacchetti di questa versione non sono firmati» and the text has the SmartScreen steps («Ulteriori informazioni», «Esegui comunque») and the macOS steps («Privacy e sicurezza», «Apri comunque»); with `yes no` the macOS steps are absent and the first paragraph says which system is signed and which is not; with `yes yes` no warning; always: the table of files with the eight names for that version, how to check `SHA256SUMS.txt` on each system, the sentence that installing over the previous version keeps settings and mailboxes; never the word "aggiornamento automatico".

- [ ] **Step 2: Run** `sh tools/tests/release.sh` — Expected: FAIL (tools missing).

- [ ] **Step 3: Write the two tools.** **Step 4:** run the tests — Expected: PASS. Add `sh tools/tests/release.sh` to the `notices` job of `ci.yml`.

- [ ] **Step 5: Write `release.yml`**

- Trigger: `push` of tags `v*` only. `permissions: contents: read` at the top; only the last job has `contents: write`.
- Job `check`: checkout, `tools/release-check.sh "$GITHUB_REF_NAME"`; outputs `version` and `prerelease` (true when the version contains `-`).
- Job `verify`: `uses: ./.github/workflows/ci.yml`, `needs: check`.
- Job `build`, `needs: [check, verify]`, matrix of three:
  - `ubuntu-22.04` (oldest standard Linux runner still offered — check the current list; the AppImage must start on Ubuntu 22.04 and Debian 12): system libraries as in `ci.yml`, bundles `appimage,deb`, CLI `cargo build --release -p invoice-cli`.
  - `windows-latest`: bundle `nsis`, CLI.
  - `macos-latest`: `rustup target add x86_64-apple-darwin aarch64-apple-darwin`, `--target universal-apple-darwin`, bundles `app,dmg`; CLI built for both targets and joined with `lipo`. The Apple variables (`APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` — check the names in Tauri's current documentation) are passed from secrets only when `APPLE_CERTIFICATE` is not empty; otherwise the ad-hoc identity of the config is used. The job outputs `signed` yes/no.
  - Each: `npm ci` and `npm run build` in `crates/app/ui`, then `npx tauri build`; rename the results to the exact asset names; CLI archive holds the binary, `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD-PARTY-NOTICES.md`, `README.md`; upload as workflow artifacts.
  - Using the official Tauri action instead of these commands is allowed only if pinned to a commit SHA and if it creates no release by itself.
- Job `release`, `needs: [check, build]` (so it runs only when every build succeeded): download the artifacts, `sha256sum` of the seven files into `SHA256SUMS.txt`, `tools/release-notes.py`, then `gh release create "$GITHUB_REF_NAME" --draft --title "Fatture <v>" --notes-file …` with `--prerelease` when `check` said so, attaching the eight files. It fails if the eight files are not all present.
- Third-party actions other than `actions/*` pinned to a commit SHA. No `pull_request_target`. No secret in `run:` lines except through `env:`.

- [ ] **Step 6: Check the workflow without running it**

Run: `python3 -c "import yaml,sys; yaml.safe_load(open('.github/workflows/release.yml'))"` (or another YAML parser at hand) and, if `actionlint` is installed, `actionlint`. Expected: no error. The real proof is Task 6.

- [ ] **Step 7: Local checks, commit.**

---

### Task 5: Documentation

**Files:**
- Modify: `README.md`
- Create: `docs/decisions/pacchetti-e-rilasci.md`
- Modify: `docs/superpowers/specs/2026-12-23-visualizzatore-fatture-design.md` (§5.8, §9, §10 point 8, §11)

- [ ] **Step 1: `README.md`** gains, in Italian and plain words: "Installare" (one paragraph per system, with the exact file name pattern and the steps for unsigned packages from the design §10); "Verificare lo scaricamento" (`SHA256SUMS.txt`: one command per system); "Passare a una versione nuova" (download and install over; nothing is lost; the app never checks by itself); "Dove stanno i dati e come disinstallare" (the real paths per system from `crates/core/src/location.rs`, the keychain entries `invoice-pec`, the `PEC/` folder inside the working folder; what the uninstaller leaves and how to remove it by hand). The checklist "Cosa non è stato provato" gains the four manual checks of design §11 (install from the release text alone; the existing list; a second `rc` over the first; uninstall).

- [ ] **Step 2: `docs/decisions/pacchetti-e-rilasci.md`**: formats and architectures and why; why there are no automatic updates (the user's decision of 2026-12-26: no key to keep for ever, no network contact by the app); how to make a release, step by step (change the version in `Cargo.toml`, commit, tag `v…`, push the tag, wait for the draft, try it, publish); how to add the Apple secrets; why Windows signing is not prepared yet.

- [ ] **Step 3: General spec**: §5.8 the update bullet becomes "no update check; the About window links to the releases page"; the proxy sentence loses its second half; §9 and §10 point 8 lose "aggiornamenti automatici"; §11 notes the formats chosen and points to the phase-4 design.

- [ ] **Step 4:** `grep -rniE "aggiornament[oi] automatic" README.md docs/` shows only sentences that say there are none. Local checks (the UI tests read the notices file: unchanged here). Commit.

---

### Task 6: First trial release `0.1.0-rc.1`

Done by the controller with the user's yes for each outward step; an implementer is dispatched only to fix what the run shows.

- [ ] **Step 1:** On `main` (Tasks 1–5 merged and pushed, CI green): set `version = "0.1.0-rc.1"` in `Cargo.toml`, `cargo update -w --offline` so `Cargo.lock` follows, set the same version in `crates/app/ui/package.json` only if a test ties them. Local checks. Commit "version 0.1.0-rc.1".
- [ ] **Step 2 (user's yes):** push `main`, then `git tag v0.1.0-rc.1 && git push origin v0.1.0-rc.1`.
- [ ] **Step 3:** `gh run watch` the `release` run. On failure: read `--log-failed`, dispatch a fix on a branch, merge, delete the tag and the failed draft if any (user's yes), bump to `-rc.2`, repeat.
- [ ] **Step 4:** On success, check the draft without publishing: `gh release view v0.1.0-rc.1 --json isDraft,isPrerelease,assets` → draft, prerelease, the eight names; download `SHA256SUMS.txt` and the two Linux files and the Linux CLI into `$TMPDIR`, `sha256sum -c`; the AppImage starts with `--invoice-renderer` and exits; `invoice --version` from the archive prints `0.1.0-rc.1`; the release text begins with the unsigned warning.
- [ ] **Step 5:** Hand the draft to the user with the manual checklist of the README. Their findings come back as fixes (new tasks) before `0.1.0`.
