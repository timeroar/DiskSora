# Clearwell

**Windows x64** · Rust + GPUI Kit · [Simplified Chinese](README.zh-CN.md) · [Releases](https://github.com/timeroar/clearwell/releases)

Clearwell shows where your disk space goes. Explore a drive, compare duplicate files, or review what an uninstalled app left behind. You choose what to remove after the scan.

![Disk usage by folder alongside a treemap of the selected drive](screenshots/gpui/disk-wide.png)

## Install or run from a folder

Download the Windows x64 package you want from [GitHub Releases](https://github.com/timeroar/clearwell/releases/latest). For a private repository, sign in with an account that has read access.

| Package | How to start | Where settings live |
| --- | --- | --- |
| Installer (`*-x64-setup.exe`) | Run the wizard, then open Clearwell from the Start menu. | Your Windows profile, under the existing `dupclean` application ID. |
| Portable (`*-windows-x64-portable.zip`) | Extract the entire archive to a trusted, writable folder. Keep `Clearwell.portable` beside `dupclean.exe` and double-click the executable. | The `config` and `cache` folders beside the executable. A custom cache location takes precedence. |

Both packages request administrator privileges. Portable mode also works with `.\dupclean.exe --portable`. System changes, installation tracking, quarantined items, and AI credentials can still be stored outside the portable folder.

## Choose a task

| Task | Where to start |
| --- | --- |
| Find large folders | Choose a drive or folder in [Overview](screenshots/gpui/overview.png) and explore the directory tree, treemap, or sunburst chart. |
| Free up space | Review [large files](screenshots/gpui/big-files.png), empty files and folders, and temporary files. |
| Organize media | [Compare duplicates](screenshots/gpui/duplicates.png) by hash or look for similar images, videos, and music. |
| Inspect files | Check for broken files, incorrect extensions, invalid names, and broken links. Remove Exif data or optimize videos. |
| Manage applications | Review [installed software](screenshots/gpui/software-list.png), updates, startup entries, and leftovers. Track installations and restore individual quarantined items. |
| Repeat a scan | Save folders, exclusions, reference paths, and options in a [scan preset](screenshots/gpui/preset-editor.png). |

**Start with a small folder.** Clearwell uses the Recycle Bin by default. Review paths and the copies you want to keep before deleting files permanently, replacing originals, or creating links. An application's own uninstaller may delete data directly. Clearwell can restore only items it quarantined.

Video analysis and transcoding require FFmpeg and FFprobe. Set their paths in Settings or confirm a separate download. Update checks, downloads, package management, and optional AI analysis use the network. You configure the AI service and confirm before sending data.

## Update Clearwell

Close other Clearwell instances. Open **Settings → General → About and updates** and select **Check for Clearwell updates**. This panel and Help also link to the [repository](https://github.com/timeroar/clearwell) and release history.

Clearwell checks for a newer stable release only when asked. It downloads the matching package after you confirm and verifies it against `SHA256SUMS`. You can apply the update immediately or keep the verified package for later.

- **Installed** — Clearwell opens the setup wizard and exits. Follow the wizard to finish the upgrade.
- **Portable** — Clearwell replaces the executable and restarts, keeping settings and cache. If the new process fails to start, Clearwell tries to restore the previous executable.

## Build from source

Install Git, rustup, Visual Studio with Desktop development with C++, and the Windows SDK. Run these commands in PowerShell from the repository root.

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal --component rustfmt
cargo +1.100.1-msvc run --locked -p clearwell-desktop
```

Development builds run with your current permissions. If Clearwell cannot read the NTFS index, it falls back to directory traversal.

```powershell
cargo +1.100.1-msvc check --workspace --all-targets --locked
cargo +1.100.1-msvc test --workspace --locked
```

To build both packages, install NSIS 3 and run `.\scripts\package-desktop.ps1`. Look in `dist\clearwell-<version>\` for the installer, portable ZIP, and `SHA256SUMS`.

## Project documentation

[Contributing](CONTRIBUTING.md) · [Code structure](docs/IMPLEMENTATION.md) · [Desktop testing](docs/GPUI.md) · [Release process](docs/RELEASE.md) · [Third-party notices](docs/THIRD_PARTY.md)

[Security and privacy](SECURITY.md) · [Agent instructions](AGENTS.md)

Clearwell's original code is by **timeroar** and is available under the [MIT License](LICENSE). The scanning engine includes a modified version of czkawka_core. Software management includes code adapted from RID-Uninstaller. Each upstream project retains its own copyright and license.
