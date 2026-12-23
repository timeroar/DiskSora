# Contributing to DiskSora

Use **English** for commit subjects and bodies, pull request titles and descriptions, changelogs, and release notes. Keep [README.md](README.md) in English and update [README.zh-CN.md](README.zh-CN.md) alongside it when behavior changes. Day-to-day discussions can be in Simplified Chinese.

Please follow our [Code of Conduct](CODE_OF_CONDUCT.md).

## Before you start

1. Create a short-lived branch from `main`. Keep each patch focused on one change. For larger changes, describe the use case, compatibility concerns, and how you plan to verify the result.
2. Follow the [Windows setup instructions](README.md#build-from-source). Reproduce issues with temporary files or demo data and add regression coverage. Avoid testing on installed applications, personal files, or the real quarantine directory.
3. Check the [module guide](docs/IMPLEMENTATION.md). The desktop UI collects user choices, the engine handles scanning and file protection, and the platform layer performs system operations. Reuse existing components and validation.

## Code and data safety

- Use Rust 2024 and UTF-8 without a BOM. Use `snake_case` for modules and functions, `UpperCamelCase` for types, and `UPPER_SNAKE_CASE` for constants. Document constraints and the safety assumptions of `unsafe` code.
- Run scans, decoding, and file operations off the UI thread. Handle failures and identify which operation failed.
- Reuse the application's theme, buttons, and dialogs. Add UI text to the language resources. Check English, Simplified Chinese, Traditional Chinese, and fallback behavior. Test narrow windows, dark mode, long paths, cancellation, and errors.
- Preserve existing settings and defaults. Explain new dependencies, review their licenses, and update `Cargo.lock`, notices, and packaging as needed.
- Exclude credentials, private paths, debug output, user data, screenshots with personal information, and build artifacts. Avoid unrelated formatting changes.

## Verify your changes

```powershell
cargo +1.100.1-msvc fmt -p disksora-desktop -p disksora-software --check
cargo +1.100.1-msvc check --workspace --all-targets --locked
cargo +1.100.1-msvc test --workspace --locked
git diff --check
```

For desktop changes, run these commands in an interactive Windows session. The script copies the debug build into `target` and uses isolated settings and sample data. Redact logs and screenshots before sharing them.

```powershell
cargo +1.100.1-msvc build --locked -p disksora-desktop
.\scripts\test-desktop.ps1 -MenuInput
```

Some ignored tests need external media tools, access to the actual Recycle Bin, or a specific environment. Check their prerequisites individually. Use a disposable Windows VM for installer, elevation, and real uninstall tests.

## Preview the website

Edit the shared bilingual template in `website/index.html`. Use Python 3.10 or newer to run
`python scripts/build-website.py`, then `python -m http.server 8080 --bind 127.0.0.1 --directory target/website`.
Check both `/` and `/en/` with JavaScript disabled. The Pages workflow publishes this same output.

## Submit a patch

Write an imperative subject that names the affected area. Use the body to explain why the change is needed and any relevant limitations. For example,

```text
fix(updater): keep portable installations on the ZIP update path

Stop when a release lacks a portable archive. Running the installer
would move the application and change where it reads settings.
```

Describe the reproduction steps, user-visible changes, test commands, results, remaining gaps, and data risks in the pull request. Include redacted screenshots for UI changes. Keep accurate author attribution and preserve the source and license of third-party work.

Original contributions are licensed under the project's [MIT License](LICENSE). Report security issues privately as described in [SECURITY.md](SECURITY.md). The project maintainer is **timeroar**.
