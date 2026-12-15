# Release Builds Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Pushing a `v*` tag builds fdt for macOS, Windows and Linux and attaches the packages to a draft GitHub Release; macOS is signed with a Developer ID, notarized and stapled.

**Architecture:** One `.github/workflows/release.yml` calls small scripts in `scripts/`, so every packaging step can be run and tested locally. macOS builds both architectures, merges them with `lipo`, bundles, signs, wraps in a DMG, notarizes, staples. Windows and Linux produce unsigned archives. A final job checksums everything and creates the draft release.

**Tech Stack:** GitHub Actions, bash, PowerShell, Apple `codesign` / `hdiutil` / `notarytool` / `stapler`, `winresource` (Windows icon), Rust 1.100.0 (pinned).

**Spec:** `docs/superpowers/specs/2026-12-15-release-builds-design.md`

## Global Constraints

- Workspace version is read from `Cargo.toml` `[workspace.package] version` (currently `0.1.0`); tags are `v<version>`.
- Bundle ID: `io.github.isolatescope.fdt` (replaces `dev.fdt.app`).
- Artifact names: `fdt-<version>-macos-universal.dmg`, `fdt-<version>-windows-x86_64.zip`, `fdt-<version>-linux-x86_64.tar.gz`, `SHA256SUMS`.
- Release is created as `--draft --prerelease` while the version is 0.x.
- Signing identity is the `Developer ID Application` certificate of team `GUCW24JWGH`. Secrets (already set on the repo): `MACOS_CERT_P12` (base64), `MACOS_CERT_PASSWORD`, `APPLE_API_KEY_P8`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER_ID`, `APPLE_TEAM_ID`.
- The release workflow triggers only on `push` of tags `v*` and `workflow_dispatch`; never `pull_request`.
- Build with `--locked`, using the pinned toolchain from `rust-toolchain.toml`.
- Secrets are never echoed, never written inside the workspace, and the temporary keychain and key file are removed in an `if: always()` step.
- No change to what the app does. `scripts/bundle-macos.sh` with no arguments must behave as before.

## Review Focus

- A tag that does not equal `v<Cargo version>` must stop the workflow before any build (task 1).
- Missing signing secrets (empty `MACOS_CERT_P12`, as on a fork) must fail the macOS job with a clear message, never ship an unsigned DMG (task 3).
- Plain `scripts/bundle-macos.sh` (ad hoc, host architecture only) must still work for daily local use (task 2).
- Windows build must not need the Visual C++ redistributable on the user's machine, so `fdt.exe` is linked with a static CRT (task 5).
- Linux archive is built on Ubuntu 24.04, so it needs glibc 2.39 or newer; the README must say so instead of letting users meet an `GLIBC_2.39 not found` error (tasks 4 and 7).

---

### Task 1: Version check script

**Files:**
- Create: `scripts/release-version.sh`
- Test: `scripts/tests/release-version-test.sh`

**Interfaces:**
- Produces: `scripts/release-version.sh [<tag>]`. Prints the workspace version on stdout. With a tag argument, exits 1 with `tag <tag> does not match Cargo version <version> (expected v<version>)` on stderr unless the tag equals `v<version>`. Later tasks call it from the workflow.

- [ ] **Step 1: Write the test** `scripts/tests/release-version-test.sh` (bash, `set -euo pipefail`, runs from repo root). Cases: no argument prints a `N.N.N` version equal to the one in `Cargo.toml`; `v<that version>` exits 0 and prints it; `v999.0.0` exits non-zero with the mismatch message on stderr; `0.1.0` without the `v` exits non-zero.
- [ ] **Step 2: Run it** with `bash scripts/tests/release-version-test.sh`. Expected: fails, script missing.
- [ ] **Step 3: Implement** `scripts/release-version.sh`, reusing the same `sed` expression `bundle-macos.sh` uses to read the version.
- [ ] **Step 4: Run the test.** Expected: all cases pass.
- [ ] **Step 5: Commit** `feat(release): add tag/version check script`.

---

### Task 2: Universal, signable macOS bundle

**Files:**
- Modify: `scripts/bundle-macos.sh`
- Test: `scripts/tests/bundle-macos-test.sh`

**Interfaces:**
- Produces: `scripts/bundle-macos.sh [--universal] [--sign <identity>] [--install]`. Output stays `target/release/bundle/fdt.app`.
  - `--universal`: `cargo build --release --locked -p fdt_app` for `aarch64-apple-darwin` and `x86_64-apple-darwin`, `lipo -create` into one binary, used as `Contents/MacOS/fdt`. Sets `MACOSX_DEPLOYMENT_TARGET=11.0`.
  - `--sign <identity>`: `codesign --force --options runtime --timestamp --sign <identity>`. Without it the behaviour is today's ad hoc signing.
  - Bundle ID becomes `io.github.isolatescope.fdt`. The header comment about "M8" is updated to point at `docs/releasing.md`.

- [ ] **Step 1: Write the test** `bundle-macos-test.sh` (skips with exit 0 and a message when not on macOS). Case A, no flags: builds, then asserts `plutil -extract CFBundleIdentifier raw` equals `io.github.isolatescope.fdt`, `codesign --verify --strict` passes and `fdt --version` from inside the bundle prints the Cargo version. Case B, `--universal` (needs both rust targets installed; skip with a message if `rustup target list --installed` lacks one): `lipo -archs` of the bundled binary prints both `arm64` and `x86_64`, and verification passes.
- [ ] **Step 2: Run it.** Expected: case A fails on the bundle ID.
- [ ] **Step 3: Implement** the flags and bundle-ID change in `bundle-macos.sh`. Unknown flags still exit 2 with the usage line, now listing all three flags. `--sign` and the default ad hoc path share one `codesign` call site.
- [ ] **Step 4: Run the test**, then run `scripts/bundle-macos.sh --universal --sign -` once by hand and confirm `lipo -archs target/release/bundle/fdt.app/Contents/MacOS/fdt`.
- [ ] **Step 5: Commit** `feat(release): universal and Developer ID signing options for the macOS bundle`.

---

### Task 3: DMG, notarization and CI keychain scripts

**Files:**
- Create: `scripts/dmg-macos.sh`, `scripts/notarize-macos.sh`, `scripts/ci-macos-keychain.sh`
- Test: `scripts/tests/macos-release-scripts-test.sh`

**Interfaces:**
- Consumes: `target/release/bundle/fdt.app` from task 2.
- Produces:
  - `scripts/dmg-macos.sh <app> <out.dmg> [--sign <identity>]`: UDZO DMG, volume name `fdt <version>` (version read from the app's `CFBundleShortVersionString`), containing the app and an `Applications` symlink; signs the DMG when `--sign` is given.
  - `scripts/notarize-macos.sh <file>`: needs env `APPLE_API_KEY_PATH`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER_ID`; runs `xcrun notarytool submit --wait`; if the status is not `Accepted` prints `notarytool log` and exits 1; then `xcrun stapler staple` and `stapler validate`. Exits 2 naming the missing variable when any is unset.
  - `scripts/ci-macos-keychain.sh setup|teardown`: `setup` needs env `MACOS_CERT_P12`, `MACOS_CERT_PASSWORD`; exits 2 with `MACOS_CERT_P12 is empty: signing secrets are not available to this run` when missing. It creates a temporary keychain in `$RUNNER_TEMP`, imports the certificate, allows `codesign` without prompt (`set-key-partition-list`), puts the keychain first in the search list, and appends `identity=<full Developer ID Application name>` to `$GITHUB_OUTPUT`. `teardown` deletes the keychain and restores the search list. Neither prints secret values.

- [ ] **Step 1: Write the test.** Skips off macOS. `dmg-macos.sh` on an ad hoc bundle from task 2 produces a DMG that `hdiutil attach -readonly -nobrowse` mounts, showing `fdt.app` and an `Applications` link (detach afterwards). `notarize-macos.sh` with the variables unset exits 2 naming `APPLE_API_KEY_PATH`. `ci-macos-keychain.sh setup` with `MACOS_CERT_P12` unset exits 2 with the message above.
- [ ] **Step 2: Run it.** Expected: fails, scripts missing.
- [ ] **Step 3: Implement the three scripts** to the signatures above. `dmg-macos.sh` stages the app and symlink in a `mktemp -d` folder and uses `hdiutil create -srcfolder`. Every script uses `set -euo pipefail` and never uses `set -x`.
- [ ] **Step 4: Run the test.** Expected: all cases pass. Real signing and notarization cannot be proven locally without exporting secrets; they are proven by the dry run in task 8.
- [ ] **Step 5: Commit** `feat(release): DMG, notarization and CI keychain scripts`.

---

### Task 4: Linux and Windows packaging

**Files:**
- Create: `scripts/package-linux.sh`, `scripts/package-windows.ps1`, `packaging/linux/fdt.desktop`, `packaging/linux/README.txt`, `packaging/windows/README.txt`
- Test: `scripts/tests/package-linux-test.sh`

**Interfaces:**
- Produces:
  - `scripts/package-linux.sh <binary> <version> <out-dir>` writes `<out-dir>/fdt-<version>-linux-x86_64.tar.gz` whose single top folder `fdt-<version>-linux-x86_64/` holds `bin/fdt`, `share/applications/fdt.desktop`, `share/icons/hicolor/<size>x<size>/apps/fdt.png` for sizes 16, 24, 32, 48, 64, 128, 256, 512 (copied from `assets/icon/linux/`), `LICENSE`, `README.txt`.
  - `scripts/package-windows.ps1 -Binary <path> -Version <v> -OutDir <dir>` writes `<dir>/fdt-<version>-windows-x86_64.zip` whose top folder `fdt-<version>-windows-x86_64/` holds `fdt.exe`, `LICENSE`, `README.txt`.
  - `fdt.desktop`: `Name=fdt`, `Comment=A fast, native Flutter DevTools`, `Exec=fdt`, `Icon=fdt`, `Categories=Development;Debugger;`. The Linux README.txt lists the runtime libraries (the same packages as the README install list, without `-dev`) and states the glibc 2.39 floor. The Windows README.txt says what a SmartScreen warning means and how to continue (More info, Run anyway).

- [ ] **Step 1: Write the test** `package-linux-test.sh`: with a dummy executable as the binary and version `9.9.9`, assert the archive name, that `tar -tzf` lists every path above, that `bin/fdt` is executable in the archive, and that `fdt.desktop` passes `desktop-file-validate` when that tool is installed (skip otherwise).
- [ ] **Step 2: Run it.** Expected: fails, script missing.
- [ ] **Step 3: Implement** both scripts and the three text files. The PowerShell script uses `Compress-Archive` and fails with a clear message if the binary is missing.
- [ ] **Step 4: Run the test.** Expected: pass. The Windows script is exercised by the dry run.
- [ ] **Step 5: Commit** `feat(release): Linux and Windows packaging scripts`.

---

### Task 5: Windows icon and static CRT

**Files:**
- Create: `crates/fdt_app/build.rs`
- Modify: `crates/fdt_app/Cargo.toml` (build-dependency), `Cargo.toml` (workspace dependency), `Cargo.lock`, `deny.toml` only if the licence check rejects the new crate

**Interfaces:**
- Produces: on Windows targets `fdt.exe` carries `assets/icon/windows/fdt.ico` and version info (ProductName `fdt`, FileDescription `A fast, native Flutter DevTools`, version from the crate). On other targets `build.rs` does nothing. The static CRT is enabled by `RUSTFLAGS=-C target-feature=+crt-static` set in the Windows release job (task 6), not in `.cargo/config.toml`, so local and CI debug builds are unchanged.

- [ ] **Step 1: Add** `winresource` as a build-dependency of `fdt_app` limited to `cfg(windows)` hosts (`[target.'cfg(windows)'.build-dependencies]`), and write `build.rs` that checks `CARGO_CFG_TARGET_OS == "windows"` before touching it, with `rerun-if-changed` on the icon.
- [ ] **Step 2: Run** `cargo build --workspace --locked` on macOS and `cargo deny check licenses`. Expected: builds and licences pass. Commit the `Cargo.lock` change, then confirm `cargo build --workspace --locked` still passes.
- [ ] **Step 3: Push the branch and read the CI result** for the existing Windows job: it must stay green. The icon itself is checked in the dry run (task 8) by extracting resources from the zip's `fdt.exe`.
- [ ] **Step 4: Commit** `feat(release): embed the icon in fdt.exe`.

---

### Task 6: Release workflow

**Files:**
- Create: `.github/workflows/release.yml`

**Interfaces:**
- Consumes: tasks 1 to 5.
- Produces: workflow `Release`. `workflow_dispatch` has no inputs and always behaves as a dry run (builds, signs, notarizes, uploads workflow artifacts, creates no release). A pushed `v*` tag runs the same jobs and then the `release` job.

- [ ] **Step 1: Write the workflow** with top-level `permissions: contents: read` and these jobs:
  - `version` (ubuntu-24.04): runs `scripts/release-version.sh "${GITHUB_REF_NAME}"` on tag runs and `scripts/release-version.sh` on dispatch; outputs `version`. Every other job `needs: version`.
  - `macos` (macos-latest): checkout; `rustup show`; `rustup target add aarch64-apple-darwin x86_64-apple-darwin`; `Swatinem/rust-cache@v2`; `scripts/ci-macos-keychain.sh setup` (id `keychain`); `scripts/bundle-macos.sh --universal --sign "${{ steps.keychain.outputs.identity }}"`; `scripts/dmg-macos.sh target/release/bundle/fdt.app dist/fdt-<version>-macos-universal.dmg --sign <identity>`; write `APPLE_API_KEY_P8` to `$RUNNER_TEMP/AuthKey.p8` and run `scripts/notarize-macos.sh`; gate checks `spctl --assess --type open --context context:primary-signature -v <dmg>`, `xcrun stapler validate <dmg>` and `codesign --verify --strict --deep` on the mounted app plus `lipo -archs`; upload `dist/` as artifact `macos`; a final `if: always()` step runs `scripts/ci-macos-keychain.sh teardown` and deletes the key file.
  - `windows` (windows-latest): `RUSTFLAGS: -C target-feature=+crt-static` at job level; build `cargo build --release --locked -p fdt_app`; run `scripts/package-windows.ps1`; smoke test `fdt.exe --version` equals the version; upload artifact `windows`.
  - `linux` (ubuntu-24.04): the CI apt dependency list, build, `scripts/package-linux.sh target/release/fdt <version> dist`, smoke test `target/release/fdt --version`; upload artifact `linux`.
  - `release` (ubuntu-24.04, `if: startsWith(github.ref, 'refs/tags/v')`, `permissions: contents: write`): download all artifacts into one folder, `sha256sum` the three files into `SHA256SUMS`, then `gh release create "$GITHUB_REF_NAME" --draft --prerelease --verify-tag --generate-notes <files> SHA256SUMS`. It fails (does not overwrite) if the release already exists.
- [ ] **Step 2: Lint** with `actionlint .github/workflows/release.yml` (install with `brew install actionlint` if missing). Expected: no errors. Confirm by reading the file that no step prints a secret, that `pull_request` is absent, and that only the `release` job has `contents: write`.
- [ ] **Step 3: Commit** `feat(release): release workflow`.

---

### Task 7: Documentation

**Files:**
- Modify: `README.md` (Install section), `CONTRIBUTING.md` (one line pointing at the release doc, only if it fits its structure)
- Create: `docs/releasing.md`

- [ ] **Step 1: README Install.** Replace "There are no prebuilt downloads yet; build it from source." with a short table of the three downloads linking to `https://github.com/IsolateScope/flutter-devtools-rs/releases/latest` (a plain link, since the first release does not exist yet), then per-platform notes: macOS opens with a double-click (signed and notarized), drag to Applications; Windows shows SmartScreen because the build is not signed yet, "More info" then "Run anyway"; Linux needs glibc 2.39 or newer (Ubuntu 24.04, Fedora 40 or later) and the runtime libraries, run `bin/fdt`. Keep "Build from source" below as the second option. Update the Status paragraph's "signed installers" mention to say Windows signing and installers are still to come.
- [ ] **Step 2: `docs/releasing.md`.** How to cut a release: bump `[workspace.package] version`, merge to master, run the Release workflow from the Actions tab as a dry run, then `git tag vX.Y.Z && git push origin vX.Y.Z`, review the draft release and publish it. Lists the six secrets and where each came from, and states that the certificate holder's name appears in Gatekeeper.
- [ ] **Step 3: Verify** that every link in the README section and every script path in `docs/releasing.md` exists (`git ls-files` for paths, `gh api` or `curl` for URLs other than the not-yet-existing releases page).
- [ ] **Step 4: Commit** `docs: how to install fdt and how to cut a release`.

---

### Task 8: Dry run, fix, and first release

**Files:** none planned; fixes land as small commits on the branch or follow-up PRs.

- [ ] **Step 1: Open the PR** from `release-builds`, wait for the existing CI to pass, and have the user merge it (workflow dispatch only works for workflows on the default branch).
- [ ] **Step 2: Run the dry run:** `gh workflow run Release --ref master`, then watch it to completion. Expected: all four jobs green, three artifacts uploaded.
- [ ] **Step 3: Inspect the artifacts.** Download them. On macOS: `spctl --assess --type open --context context:primary-signature -v` and `xcrun stapler validate` on the DMG; mount it, run `fdt --version` from the app; confirm `codesign -dvv` shows `Authority=Developer ID Application` and `flags=0x10000(runtime)`. Check the Windows zip contains the three files and that `fdt.exe` has an icon (open the zip's exe properties or inspect resources). Check the Linux archive listing and that `bin/fdt --version` runs in an `ubuntu:24.04` container if Docker is available. Fix anything found, repeat from step 2.
- [ ] **Step 4: Delete the exported certificate** `the exported fdt-developer-id.p12`, now that the CI run has proven the password and certificate work (use `rm -P`).
- [ ] **Step 5: Ask the user before tagging.** With their go-ahead: `git tag v0.1.0 && git push origin v0.1.0`, confirm the draft release has four files, show the user the draft, and publish only when they say so.
- [ ] **Step 6: After publishing,** update `IsolateScope/.github` `profile/README.md` (it says "There are no prebuilt downloads yet") and the repo README link, each as its own small commit or PR.
