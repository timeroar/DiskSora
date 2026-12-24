# Windows x64 releases and updates

## Build the packages

Install Python 3.11 or newer, Git, Rust 1.100.1 for MSVC x64, the Visual Studio C++ build tools, the Windows SDK, NSIS 3, and the Windows .NET Framework 4.8 components (WPF and the 64-bit C# compiler). Run these commands from the repository root in PowerShell.

```powershell
.\scripts\package-desktop.ps1 -Tag v0.1.6
Get-Content .\dist\disksora-0.1.6\SHA256SUMS
Get-FileHash .\dist\disksora-0.1.6\DiskSora-* -Algorithm SHA256
```

Replace `0.1.6` with the workspace version from `Cargo.toml`. The script rejects a mismatched tag. Both packages use the same GPUI executable with a verified administrator manifest and PerMonitorV2 DPI awareness.

| File | Purpose |
| --- | --- |
| `DiskSora-<version>-x64-setup.exe` | Lets you choose a folder (default `Program Files\DiskSora`), reuses the installed path on upgrade, and creates a Start menu shortcut, an optional desktop shortcut, and a Windows uninstall entry. |
| `DiskSora-<version>-windows-x64-portable.zip` | Extract to a trusted, writable folder. Leave `DiskSora.portable` beside `DiskSora.exe`. |
| `latest.json` | Public stable update manifest with version, exact filenames and SHA-256 hashes. Regenerate it together with the checksums after signing or repackaging. |
| `SHA256SUMS` | Lists both package hashes. Recalculate them after signing or repackaging. |

## Verify Windows setup

Run `.\scripts\package-desktop.ps1 -TestSetup` for isolated English and Simplified Chinese setup tests. The script reports the screenshot directories. Test builds extract the actual application to a new folder with spaces and Chinese characters, use a local test shortcut, skip machine registration and simulate application launch.

The setup EXE embeds the WPF interface, background artwork, MIT license and NSIS engine. The first screen lets users edit the destination, review the license and install directly. Consent starts checked. Clearing it disables installation. On completion the launch and desktop shortcut options both start checked and apply on Finish. Silent setup accepts `/S` with an optional final `/D=C:\Path With Spaces\DiskSora` and skips the finish actions.

## Check the update path

Open **Settings → General → About and updates**. The updater uses the system curl over HTTPS to check the latest stable release of `timeroar/DiskSora` on request. It accepts only a higher stable semantic version and the matching package type.

Publish both packages, `latest.json` and `SHA256SUMS` on the same public stable release. Verify that https://github.com/timeroar/DiskSora/releases/latest/download/latest.json works anonymously. The client reads the manifest once and downloads the selected file from the corresponding version tag. It does not use the GitHub API or local credentials. Releases without a public manifest cannot serve these clients.

After the user confirms, DiskSora downloads the package and checks it against the hash in `latest.json`. It discards failed downloads. The user can save a verified package for later or apply it immediately.

- The installed edition opens the setup window and exits. If the user cancels setup, they can reopen the previous version.
- The portable edition reads only `DiskSora.exe` from the ZIP root. It keeps settings and cache, saves the previous executable as `DiskSora.exe.previous`, and attempts to restore it if the new process fails to launch. The next update replaces this backup. Close all instances before manually restoring the backup. The `--portable` flag still works.

## Verify the distribution materials

Run `python scripts/windows-notices.py --output target/notices-check`.
After dependency changes, inspect the new terms and upstream notices, then
use `--update` to refresh the checked-in inventory. Review its diff before
committing. The CI and packaging steps run without this flag and reject drift.
Build from a clean checkout. Source files in the archive are selected from
Git-tracked workspace paths. Check that all build inputs are tracked.

Inspect NOTICE and licenses/ in both editions. Extract Sources.zip and follow
[RELINK.md](RELINK.md) with a local rawler change. Verify versioned source
archives before publishing. For portable in-app updates, extract the matching
ZIP to refresh notices and sources alongside the updated executable.

## Before publishing

- [ ] Review source files, commit history, author email addresses, logs, and screenshots for private information. If publishing a source snapshot, start with a clean directory and exclude private history.
- [ ] Review [third-party notices](THIRD_PARTY.md), source distribution requirements, build materials, and the private security reporting channel.
- [ ] Run the [contribution checks](../CONTRIBUTING.md) and [desktop regression tests](GPUI.md). Record skipped cases. Cover Windows 10 and 11, narrow windows, scaling, languages, whole-drive scans, cancellation, file protection, and settings compatibility.
- [ ] Check the Simplified Chinese desktop shortcut label in the installer and the Overview startup page in both editions. Test a custom folder with spaces and non-ASCII characters, then verify the upgrade path and uninstall location.
- [ ] In a disposable Windows VM, test fresh installation, upgrades, shortcuts, uninstall, user data retention, portable mode, and elevation. Check third-party uninstallers, package updates, restart prompts, and quarantine restores separately.
- [ ] Build in a clean environment and inspect binaries for local paths, usernames, debug information, and secrets. Check signatures separately from SHA-256 hashes.

## Create a release draft

Enable `DISKSORA_RELEASE_ENABLED` only after the maintainer approves the release. A trusted maintainer can then push a `v<version>` tag matching the workspace version. The [Windows workflow](../.github/workflows/release.yml) builds and checks both packages, then uploads them with `latest.json` and `SHA256SUMS` to a GitHub Release draft.

Write the title and release notes in English. Review generated notes for untranslated PR titles, describe changes visible to users, and call out migration steps or known limitations. Check the files, signatures, and hashes before publishing a stable release. Drafts and prereleases are excluded from update checks.
