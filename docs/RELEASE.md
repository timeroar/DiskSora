# Windows x64 releases and updates

## Build the packages

Install Rust 1.100.1 for MSVC x64, the Visual Studio C++ build tools, the Windows SDK, and NSIS 3. Run these commands from the repository root in PowerShell.

```powershell
.\scripts\package-desktop.ps1 -Tag v0.1.2
Get-Content .\dist\clearwell-0.1.2\SHA256SUMS
Get-FileHash .\dist\clearwell-0.1.2\Clearwell-* -Algorithm SHA256
```

Replace `0.1.2` with the workspace version from `Cargo.toml`. The script rejects a mismatched tag. Both packages use the same GPUI executable with a verified administrator manifest and PerMonitorV2 DPI awareness.

| File | Purpose |
| --- | --- |
| `Clearwell-<version>-x64-setup.exe` | Installs to `Program Files\Clearwell` and creates a Start menu shortcut, an optional desktop shortcut, and a Windows uninstall entry. |
| `Clearwell-<version>-windows-x64-portable.zip` | Extract to a trusted, writable folder. Leave `Clearwell.portable` beside `dupclean.exe`. |
| `SHA256SUMS` | Lists both package hashes. Recalculate them after signing or repackaging. |

## Check the update path

Open **Settings → General → About and updates**. The updater uses the system curl over HTTPS to check the latest stable release of `timeroar/clearwell` on request. It accepts only a higher stable semantic version and the matching package type.

Private repositories require read access. When anonymous access fails, Windows can use the saved GitHub login from Git, an existing DPAPI configuration, or `CLEARWELL_GITHUB_TOKEN`. Keep credentials out of source files, logs, and packages.

After the user confirms, Clearwell downloads the package and checks it against `SHA256SUMS`. It discards failed downloads. The user can save a verified package for later or apply it immediately.

- The installed edition starts the setup wizard and exits. If the user cancels setup, they can reopen the previous version.
- The portable edition reads only `dupclean.exe` from the ZIP root. It keeps settings and cache, saves the previous executable as `dupclean.exe.previous`, and attempts to restore it if the new process fails to launch. The next update replaces this backup. Close all instances before manually restoring the backup. The `--portable` flag still works.

## Before publishing

- [ ] Review source files, commit history, author email addresses, logs, and screenshots for private information. If publishing a source snapshot, start with a clean directory and exclude private history.
- [ ] Review [third-party notices](THIRD_PARTY.md), source distribution requirements, build materials, and the private security reporting channel.
- [ ] Run the [contribution checks](../CONTRIBUTING.md) and [desktop regression tests](GPUI.md). Record skipped cases. Cover Windows 10 and 11, narrow windows, scaling, languages, whole-drive scans, cancellation, file protection, and settings compatibility.
- [ ] In a disposable Windows VM, test fresh installation, upgrades, shortcuts, uninstall, user data retention, portable mode, and elevation. Check third-party uninstallers, package updates, restart prompts, and quarantine restores separately.
- [ ] Build in a clean environment and inspect binaries for local paths, usernames, debug information, and secrets. Check signatures separately from SHA-256 hashes.

## Create a release draft

Enable `CLEARWELL_RELEASE_ENABLED` only after the maintainer approves the release. A trusted maintainer can then push a `v<version>` tag matching the workspace version. The [Windows workflow](../.github/workflows/release.yml) builds and checks both packages, then uploads them and `SHA256SUMS` to a GitHub Release draft.

Write the title and release notes in English. Review generated notes for untranslated PR titles, describe changes visible to users, and call out migration steps or known limitations. Check the files, signatures, and hashes before publishing a stable release. Drafts and prereleases are excluded from update checks.
