<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/disksora-dark.svg">
    <img src="docs/readme/disksora-light.svg" width="900" alt="DiskSora">
  </picture>
  <br>
  <strong>See where disk space goes. Choose what stays.</strong>
</p>

<p align="center">
  <strong>English</strong> &nbsp; / &nbsp; <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://github.com/timeroar/DiskSora/releases/tag/v0.1.5"><img src="docs/readme/platform.svg" width="414" alt="DiskSora v0.1.5 · Windows x64 · Rust · GPUI Kit · MIT"></a>
</p>

<p align="center">
  <a href="https://github.com/timeroar/DiskSora/releases/download/v0.1.5/DiskSora-0.1.5-x64-setup.exe"><img src="docs/readme/setup-en.svg" height="40" alt="Download installer"></a>
  &nbsp;
  <a href="https://github.com/timeroar/DiskSora/releases/download/v0.1.5/DiskSora-0.1.5-windows-x64-portable.zip"><img src="docs/readme/portable-en.svg" height="40" alt="Download portable ZIP"></a>
</p>

<p align="center">
  <a href="https://disksora.com/en/">Website</a> · <a href="#features">Features</a> · <a href="#download">Download</a> · <a href="#updates">Updates</a> · <a href="#build-from-source">Build</a> · <a href="#docs">Docs</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/studio-en-dark.png">
    <img src="docs/readme/studio-en-light.png" width="900" alt="DiskSora disk usage view with the Studio folder tree and a sunburst chart">
  </picture>
</p>

DiskSora is a Windows desktop app for exploring disk usage, comparing files, and managing software. DiskSora opens on Overview. Choose a tool and start with one folder. Review the results before you change anything.

## Features

Select a demo to see the actual interface. The demos use sample data.

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="screenshots/gpui/disk-wide.png"><img src="docs/readme/space-en.svg" width="400" alt="A treemap highlights Videos, which takes up half of Studio."></a>
      <h3>Disk usage</h3>
      <p>Find large folders on a treemap. Explore their contents in a sunburst chart.</p>
    </td>
    <td width="50%" valign="top">
      <a href="screenshots/gpui/duplicates.png"><img src="docs/readme/duplicates-en.svg" width="400" alt="Two copies of Summit.jpg appear in different folders."></a>
      <h3>Duplicate files</h3>
      <p>Compare file hashes and mark reference folders to protect the originals.</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="screenshots/gpui/software-updates.png"><img src="docs/readme/updates-en.svg" width="400" alt="Two sample apps finish updating in sequence."></a>
      <h3>Software updates</h3>
      <p>Queue app updates, follow their progress, and check individual logs.</p>
    </td>
    <td width="50%" valign="top">
      <a href="screenshots/gpui/quarantine-items.png"><img src="docs/readme/restore-en.svg" width="400" alt="A quarantined file returns to its original folder."></a>
      <h3>Quarantine</h3>
      <p>Find an uninstaller from a shortcut, review leftover files and restore quarantined items individually.</p>
    </td>
  </tr>
</table>

In the **Disk usage** tree, click to select, double-click to open a folder, or hold **Ctrl** to select multiple items. Drag the divider after **Name** to resize the column. Double-click it to reset the width. Hover over a name to see the full path. **Shift+Delete** asks for confirmation before permanently deleting the selection without using the Recycle Bin.

Compare similar images, videos, and music. Explore [large files](screenshots/gpui/big-files.png), temporary files, and empty files or folders. Check for broken files, incorrect extensions, invalid names, or broken links. Save folders, exclusions, and options as a [scan preset](screenshots/gpui/preset-editor.png).

## Download

Choose a **Windows x64** package from [v0.1.5](https://github.com/timeroar/DiskSora/releases/tag/v0.1.5) or check the [latest release](https://github.com/timeroar/DiskSora/releases/latest).

- **[Installer](https://github.com/timeroar/DiskSora/releases/download/v0.1.5/DiskSora-0.1.5-x64-setup.exe)** — Choose the installation folder and review the license on the first screen. Launch and desktop shortcut options are checked by default on completion. Upgrades default to the existing folder. To move DiskSora, uninstall the old copy first. Settings stay in your Windows profile under `DiskSora`.
- **[Portable ZIP](https://github.com/timeroar/DiskSora/releases/download/v0.1.5/DiskSora-0.1.5-windows-x64-portable.zip)** — Extract the whole archive to a trusted, writable folder. Keep `DiskSora.portable` next to `DiskSora.exe` and double-click the executable. You can also run `.\DiskSora.exe --portable`.

Both packages include `NOTICE` and `licenses/Sources.zip` with [rebuild instructions](docs/RELINK.md). The portable updater replaces only the executable. Extract the full ZIP to refresh the accompanying materials.

Both builds request administrator privileges. The v0.1.5 installer is unsigned. Compare the SHA-256 hash of your download with [SHA256SUMS](https://github.com/timeroar/DiskSora/releases/download/v0.1.5/SHA256SUMS).

## Updates

Close other instances and open **Settings → General → About and updates**. Select **Check for DiskSora updates**. The app checks for a newer stable release on request. After you confirm, it downloads the matching package and verifies its SHA-256 checksum.

- **Installed** — Confirm the installation folder and select **Install now**.
- **Portable** — DiskSora replaces the executable and restarts. Settings and cache stay in place. If the new process fails to start, DiskSora tries to restore the previous executable.

You can also keep the verified package for later. See the [release history](https://github.com/timeroar/DiskSora/releases) for changes.

## Before you clean up

DiskSora uses the Recycle Bin by default. Check the paths and copies you want to keep before deleting permanently, replacing originals, or creating links. Third-party uninstallers can delete data directly. DiskSora can restore only the items it quarantined.

<details>
<summary><strong>Portable storage, media tools, and network access</strong></summary>

Portable mode puts `config` and `cache` beside the executable unless you override the cache path. System changes, installation tracking, quarantined data, and AI credentials can still reside outside that folder.

You can remove Exif data or optimize videos. Video analysis and transcoding require FFmpeg and FFprobe. Set their paths in Settings or confirm a separate download.

Update checks, downloads, package management, and optional AI analysis use the network. You configure the AI service and confirm before sending data. Read the [security and privacy guide](SECURITY.md).

</details>

## Build from source

<details>
<summary><strong>Windows prerequisites, commands, and packaging</strong></summary>

Install Git, rustup, Visual Studio with Desktop development with C++, and the Windows SDK. Run these commands in PowerShell from the repository root.

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal --component rustfmt
cargo +1.100.1-msvc run --locked -p disksora-desktop
```

Development builds run with your current permissions. If DiskSora cannot read the NTFS index, it falls back to directory traversal.

```powershell
cargo +1.100.1-msvc check --workspace --all-targets --locked
cargo +1.100.1-msvc test --workspace --locked
```

To build both packages, install Python 3.11 or newer and NSIS 3, enable .NET Framework 4.8 with WPF and run `.\scripts\package-desktop.ps1`. Look in `dist\disksora-<version>\` for the installer, portable ZIP, and `SHA256SUMS`.

</details>

## Docs

[Contributing](CONTRIBUTING.md) · [Architecture](docs/IMPLEMENTATION.md) · [Desktop testing](docs/GPUI.md) · [Releases](docs/RELEASE.md) · [Agent instructions](AGENTS.md)

[Code of Conduct](CODE_OF_CONDUCT.md) · [Security and privacy](SECURITY.md) · [NOTICE](NOTICE) · [Third-party notices](docs/THIRD_PARTY.md)

DiskSora's original code is by **timeroar** and is available under the [MIT License](LICENSE). The scanning engine includes a modified version of czkawka_core. Software management includes code adapted from RID-Uninstaller. Each upstream project retains its own copyright and license.

<p align="center"><a href="https://github.com/timeroar/DiskSora">timeroar / DiskSora</a> · <a href="https://github.com/timeroar/DiskSora/releases">Release history</a> · <a href="README.zh-CN.md">简体中文</a></p>
