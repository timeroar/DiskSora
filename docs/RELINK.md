# Rebuild DiskSora with a modified rawler

Each Windows package built by the current packaging script contains
`licenses/Sources.zip`. Extract it into a short writable path such as
`C:\src\DiskSora`. The archive contains the workspace sources, the patched
czkawka_core, Cargo manifests and lockfile, and the original rawler and MPL
source archives in `sources/`. The crates are gzip-compressed tar files.
Their SHA-256 digests are recorded in Cargo.lock.

For an older package without Sources.zip, check out its matching Git tag
from https://github.com/timeroar/DiskSora and create a sources directory.
Download the rawler version in that tag's Cargo.lock from crates.io.
For v0.1.4 the file is
[rawler-0.7.2.crate](https://static.crates.io/crates/rawler/rawler-0.7.2.crate).
Save it under sources and compare its SHA-256 with the lockfile.

## Windows x64

Install Visual Studio C++ desktop tools, the Windows SDK and rustup.
In PowerShell at the extracted workspace root, run the following commands.
The first build fetches the remaining dependencies from crates.io.

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal
cargo +1.100.1-msvc build --locked --release -p disksora-desktop
tar -xf sources/rawler-0.7.2.crate -C sources
```

Edit the library under `sources/rawler-0.7.2`. In the root Cargo.toml, add
this line **inside the existing [patch.crates-io] section** alongside
czkawka_core, preserving the existing patch.

```toml
rawler = { path = "sources/rawler-0.7.2" }
```

Rebuild without `--locked` once so Cargo can record the local path.
Review the tree for the local rawler directory, then relink.

```powershell
cargo +1.100.1-msvc tree -p disksora-desktop -i rawler
cargo +1.100.1-msvc build --locked --release -p disksora-desktop
```

The result is `target/release/disksora-desktop.exe` unless CARGO_TARGET_DIR
overrides the target directory. This executable runs with the caller's
permissions. The distribution packaging step applies a separate administrator
manifest. No installer, signing key, or publisher approval is needed to use
your rebuild. Restore Cargo.toml and Cargo.lock from the archive to switch back.

To inspect or change an MPL crate, extract its matching archive the same way
and use its own package name and directory in the patch section.
