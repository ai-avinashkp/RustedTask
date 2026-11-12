# Packaging

## Windows installer (.msi)

Requires [WiX Toolset v3](https://wixtoolset.org/) and `cargo install cargo-wix`.

```sh
# 1. Bump `version` in the root Cargo.toml ([workspace.package]).
# 2. Build the release exe + installer:
cargo wix -p rustedtask -o target/wix/
```

Output: `target/wix/rustedtask-<version>-x86_64.msi`. The template is
[`crates/app/wix/main.wxs`](crates/app/wix/main.wxs).

### Why a per-user install

RustedTask stores its data in a `storage\` folder next to the executable
(`crates/core/src/storage.rs`). Program Files isn't writable by a standard
user, so the installer targets `%LOCALAPPDATA%\Programs\RustedTask` instead:

- no UAC prompt;
- `storage\` stays writable;
- `storage\` is created at runtime, so the installer never tracks it —
  upgrades and uninstalls leave the user's tasks in place. Delete the folder
  by hand for a full wipe.

Upgrades: keep `UpgradeCode` in `main.wxs` unchanged forever. Installing a
higher version automatically replaces the old one (`MajorUpgrade`); a lower
version is refused.

The `ICE91` linker warning is expected for a per-user-only package.

## Portable build

`cargo build --release`, then copy `target/release/RustedTask.exe` anywhere
writable. Its `storage\` folder appears beside it on first run.
