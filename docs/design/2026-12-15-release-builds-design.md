# Release builds: design

Date: 2026-12-15. Pulls the packaging part of milestone M8 (spec §12.2) forward so other
developers can download IsolateScope instead of building it from source.

## Intent

IsolateScope is public under the IsolateScope organisation but has no downloads. A Flutter developer who
wants to try it has to install Rust and build it. Pushing a version tag should produce installable
builds for macOS, Windows and Linux on a GitHub Release.

## Goals

- A `v*` tag builds all three platforms and attaches the files, plus `SHA256SUMS`, to a draft
  GitHub Release marked pre-release.
- macOS: a universal (arm64 and x86_64) `IsolateScope.app` in a DMG, signed with a Developer ID
  Application certificate under the hardened runtime, notarized and stapled. It opens with a
  double-click and no Gatekeeper warning.
- Windows: a zip holding `isolatescope.exe`, with the icon embedded. Unsigned.
- Linux: a tar.gz with the binary, a `.desktop` file, icons, LICENSE and a note on runtime libraries.
- A manual dry run builds, signs and notarizes everything and uploads the files as workflow
  artifacts without creating a release.
- README Install section: a download table and first-run notes.

## Non-goals

- Windows code signing, an MSI or MSIX, Linux AppImage, deb or rpm packages, Homebrew, an
  in-app update check. Each can follow once this exists (spec M8 keeps them).
- Changing what the app does.

## Anti-goals

- Signing secrets must never be printed, written to the workspace, or reachable from pull
  requests. The release workflow runs only on tags and manual dispatch.
- A tag that does not match the Cargo version must not publish.

## Constraints

- Signing identity: the Developer ID Application certificate of team GUCW24JWGH, already in the
  repo secrets (`MACOS_CERT_P12`, `MACOS_CERT_PASSWORD`). Notarization uses the App Store
  Connect API key secrets (`APPLE_API_KEY_P8`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER_ID`).
  Gatekeeper shows the certificate holder's name as the developer.
- GPUI needs Metal on macOS, Vulkan or Wayland/X11 on Linux and DirectX on Windows; release
  binaries are dynamically linked against system libraries on Linux.
- The workspace pins `rust-toolchain.toml`; release jobs use the same toolchain and `--locked`.

## Approaches considered

1. **One `release.yml` with per-OS jobs and packaging scripts in `scripts/` (chosen).** The
   scripts run locally too, so a packaging problem can be reproduced without CI.
2. A third-party release action (cargo-dist, tauri-action). Less code, but it does not know our
   macOS bundle, and the signing flow would be hidden inside it.
3. Per-architecture macOS zips. Simpler, but users must pick an architecture and Gatekeeper
   handles zips less cleanly than a notarized DMG.

## Decisions (open to change)

- Bundle ID: `io.github.isolatescope.isolatescope`.
- Releases are tagged `vMAJOR.MINOR.PATCH`; the first is `v0.1.0` and is marked pre-release.
- Artifact names: `isolatescope-<version>-macos-universal.dmg`, `isolatescope-<version>-windows-x86_64.zip`,
  `isolatescope-<version>-linux-x86_64.tar.gz`, `SHA256SUMS`.
- `bundle-macos.sh` gains `--universal` and `--sign <identity>` and keeps its current
  ad-hoc local behaviour with no arguments. DMG creation is a separate `scripts/dmg-macos.sh`.
- The Windows icon is embedded by a `build.rs` in `isolatescope_app` using the `winresource` crate,
  active only on Windows.
- Linux arm64 and Windows arm64 are out of scope for now.

## Left to the implementer

Entitlements for the hardened runtime (start with none, add only what notarization or a launch
test shows is needed), exact DMG layout, runner image versions, and the wording of the README
first-run notes.

## Verification

A dry run on the branch must show: the DMG passes `spctl --assess --type open` and
`xcrun stapler validate`; the app inside launches (`isolatescope --version`); the Windows and Linux
binaries run `isolatescope --version`; `SHA256SUMS` matches. Only then is a tag cut.
