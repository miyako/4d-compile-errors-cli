# 4dcompile-errors

Read-only CLI for the `4dcompile-errors` skill.

* `lookup` finds a 4D compiler diagnostic by id, group, family or message
  text in any shipped localization, then prints its repair procedure.
* `context` shows the logical statement around a reported source line,
  including comments, string literals, multi-line calls and token suffixes.
* `build-catalogue` rebuilds the message data and Markdown indexes from the
  4D compiler XLIFF files (maintainer command).

The catalogue is embedded at build time from `data/messages.json`; the
repair-family definitions are maintained in `data/families.json`. No 4D
installation or network access is needed at runtime.

## Build

```sh
cargo build --release --locked
./target/release/4dcompile-errors lookup --id 527.5
./target/release/4dcompile-errors context path/to/Caller.4dm 42
```

Requires Rust 1.85 or later. MIT licensed.

## Releases

Manual dispatch of `.github/workflows/release.yml` tests the crate and
publishes:

* `4dcompile-errors-macos-universal.tar.xz` — Developer ID signed and
  notarized; contains the universal `4dcompile-errors` executable.
* `4dcompile-errors-linux-x64.tar.gz` — unsigned Linux x64 executable.
* `4dcompile-errors-linux-arm64.tar.gz` — unsigned Linux arm64 executable.
* `4dcompile-errors-windows-x64.zip` — x64 executable signed through
  `miyako/4d-windows-signing` and Authenticode-verified; contains
  `4dcompile-errors.exe`.
* `4dcompile-errors-windows-x64.sha256` and `SHA256SUMS`.

The Windows release job is enrolled in the central signing policy for
`miyako/4d-compile-errors-cli`, workflow `.github/workflows/release.yml` on
`main`, with the exact file `4dcompile-errors.exe`. The macOS signing and
notarization steps use the `APPLE_*`, `KEYCHAIN_PASSWORD` and
`NOTARYTOOL_*` repository secrets.

The skills repository consumes these prebuilt assets through its `4dtools`
provisioning instructions. It does not build or re-sign this crate.

## Rebuild the message data

```sh
./target/release/4dcompile-errors build-catalogue \
  --resources "/path/to/4D Compiler.bundle/Contents/Resources" \
  --families data/families.json \
  --out data/messages.json \
  --index-dir /path/to/skills/4d-skills/skills/4dcompile-errors/references
```

`--index-dir` is optional; without it the Markdown indexes are written next
to the output JSON. `data/families.json` is the source of the repair
procedures and precision guards; per-message family assignments and group
labels remain in `data/messages.json`.
