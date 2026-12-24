//! 仅用户主动检查 DiskSora 时读取稳定版。此模块不执行安装，也不写程序目录。

use crate::{VERSION, external_tools::sha256_file};
use semver::Version;
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// 关于页和更新器共用，只允许 owner/repo，禁止填完整 URL。
pub const GITHUB_REPO: Option<&str> = Some("timeroar/DiskSora");

const METADATA_LIMIT: u64 = 2 * 1024 * 1024;
const PACKAGE_LIMIT: u64 = 512 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    NoAddress,
    NoCurl,
    NoRelease,
    Network,
    InvalidRelease,
    MissingPackage,
    MissingChecksum,
    Mismatch,
    File,
}

#[derive(Debug)]
pub enum Check {
    Current,
    Available(Update),
}

#[derive(Debug)]
pub struct Update {
    filename: String,
    package_url: String,
    sha256: String,
}

#[derive(Deserialize)]
struct Release {
    version: String,
    files: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    sha256: String,
}

fn repository(config: Option<&str>) -> Result<&str, Error> {
    let repo = config.ok_or(Error::NoAddress)?;
    let (owner, name) = repo.split_once('/').ok_or(Error::NoAddress)?;
    for part in [owner, name] {
        if matches!(part, "" | "." | "..")
            || !part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        {
            return Err(Error::NoAddress);
        }
    }
    Ok(repo)
}

pub fn repository_url() -> Option<String> {
    repository(GITHUB_REPO)
        .ok()
        .map(|repo| format!("https://github.com/{repo}"))
}

pub fn check(portable: bool) -> Result<Check, Error> {
    check_with(GITHUB_REPO, VERSION, portable, fetch)
}

fn check_with(
    config: Option<&str>,
    current: &str,
    portable: bool,
    mut fetch: impl FnMut(&str, &Path, u64) -> Result<u16, Error>,
) -> Result<Check, Error> {
    // 先判断地址，未配置时连临时文件和 curl 子进程都不创建。
    let repo = repository(config)?;
    let dir = tempfile::tempdir().map_err(|_| Error::File)?;
    let path = dir.path().join("latest.json");
    let base = format!("https://github.com/{repo}/releases");
    let url = format!("{base}/latest/download/latest.json");
    let status = fetch(&url, &path, METADATA_LIMIT)?;
    if status == 404 {
        return Err(Error::NoRelease);
    }
    http_result(status)?;
    let json = fs::read(path).map_err(|_| Error::File)?;
    let release: Release = serde_json::from_slice(&json).map_err(|_| Error::InvalidRelease)?;
    let latest = Version::parse(&release.version).map_err(|_| Error::InvalidRelease)?;
    let current = Version::parse(current).map_err(|_| Error::InvalidRelease)?;
    if !latest.pre.is_empty() {
        return Err(Error::InvalidRelease);
    }
    if !latest.cmp_precedence(&current).is_gt() {
        return Ok(Check::Current);
    }

    let filename = if portable {
        format!("{}-{latest}-windows-x64-portable.zip", crate::PRODUCT_NAME)
    } else {
        format!("{}-{latest}-x64-setup.exe", crate::PRODUCT_NAME)
    };
    let mut matches = release
        .files
        .into_iter()
        .filter(|file| file.name == filename);
    let asset = matches.next().ok_or(Error::MissingPackage)?;
    if matches.next().is_some()
        || asset.sha256.len() != 64
        || !asset.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(Error::MissingChecksum);
    }
    // 固定到检查时的版本，避免用户确认期间 latest 指向其他发布。
    Ok(Check::Available(Update {
        package_url: format!("{base}/download/v{latest}/{filename}"),
        filename,
        sha256: asset.sha256,
    }))
}

/// Keep the package read-only through handoff, including the confirmation dialog.
#[derive(Debug)]
pub struct VerifiedPackage {
    pub path: PathBuf,
    pub file: fs::File,
    directory: tempfile::TempDir,
}

impl VerifiedPackage {
    pub fn keep(self) -> PathBuf {
        let _ = self.directory.keep();
        self.path
    }
}

impl Update {
    pub fn filename(&self) -> &str {
        &self.filename
    }

    /// 必须在用户确认后调用。校验前使用 .part，失败时连同临时目录一起清理。
    pub fn download(&self) -> Result<PathBuf, Error> {
        self.download_verified().map(VerifiedPackage::keep)
    }

    pub fn download_verified(&self) -> Result<VerifiedPackage, Error> {
        self.download_with(fetch)
    }

    fn download_with(
        &self,
        mut fetch: impl FnMut(&str, &Path, u64) -> Result<u16, Error>,
    ) -> Result<VerifiedPackage, Error> {
        let dir = tempfile::Builder::new()
            .prefix("DiskSora-")
            .tempdir()
            .map_err(|_| Error::File)?;
        let partial = dir.path().join("download.part");
        let status = fetch(&self.package_url, &partial, PACKAGE_LIMIT)?;
        if status == 404 {
            return Err(Error::MissingPackage);
        }
        http_result(status)?;
        let expected = &self.sha256;
        let actual = sha256_file(&partial).map_err(|_| Error::File)?;
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(Error::Mismatch);
        }
        let path = dir.path().join(&self.filename);
        fs::rename(partial, &path).map_err(|_| Error::File)?;
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // FILE_SHARE_READ
        }
        let file = options.open(&path).map_err(|_| Error::File)?;
        if !sha256_file(&path)
            .map_err(|_| Error::File)?
            .eq_ignore_ascii_case(expected)
        {
            return Err(Error::Mismatch);
        }
        Ok(VerifiedPackage {
            path,
            file,
            directory: dir,
        })
    }
}

fn http_result(status: u16) -> Result<(), Error> {
    match status {
        200..=299 => Ok(()),
        _ => Err(Error::Network),
    }
}

fn fetch(url: &str, dest: &Path, limit: u64) -> Result<u16, Error> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        // 启动时可能把第三方视频工具加入了 PATH，自身更新只用系统的 curl。
        let root = std::env::var_os("SystemRoot").ok_or(Error::NoCurl)?;
        let mut cmd = Command::new(PathBuf::from(root).join("System32").join("curl.exe"));
        cmd.creation_flags(0x08000000);
        cmd
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new("curl");
    cmd.env_remove("DISKSORA_GITHUB_TOKEN")
        .args([
            "-q",
            "-sSL",
            "--write-out",
            "%{http_code}",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "15",
            "--max-time",
            if limit == PACKAGE_LIMIT { "1200" } else { "60" },
            "--user-agent",
            concat!("DiskSora/", env!("CARGO_PKG_VERSION")),
            "--max-filesize",
        ])
        .arg(limit.to_string())
        .arg("--output")
        .arg(dest)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let output = cmd.arg(url).output().map_err(|_| Error::NoCurl)?;
    if !output.status.success() {
        return Err(Error::Network);
    }
    let status = std::str::from_utf8(&output.stdout)
        .ok()
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or(Error::Network)?;
    if (200..=299).contains(&status) && fs::metadata(dest).map_err(|_| Error::File)?.len() > limit {
        return Err(Error::InvalidRelease);
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const SETUP: &str = "DiskSora-0.10.0-x64-setup.exe";
    const ZIP: &str = "DiskSora-0.10.0-windows-x64-portable.zip";

    #[test]
    fn no_address_never_starts_transport() {
        for config in [
            None,
            Some(""),
            Some("/"),
            Some(".. /repo"),
            Some("a/../b"),
            Some("a/b?x"),
        ] {
            let result = check_with(config, VERSION, false, |_, _, _| panic!("不应联网"));
            assert_eq!(result.unwrap_err(), Error::NoAddress);
        }
    }

    fn fixture(version: &str, files: serde_json::Value, portable: bool) -> Result<Check, Error> {
        check_with(Some("owner/repo"), "0.9.0", portable, |url, path, limit| {
            assert_eq!(
                url,
                "https://github.com/owner/repo/releases/latest/download/latest.json"
            );
            assert_eq!(limit, METADATA_LIMIT);
            fs::write(
                path,
                serde_json::json!({"version":version,"files":files}).to_string(),
            )
            .unwrap();
            Ok(200)
        })
    }

    #[test]
    fn errors_do_not_trigger_a_second_request() {
        for status in [401, 403, 404, 429, 500, 200] {
            let mut calls = 0;
            let result = check_with(GITHUB_REPO, VERSION, false, |_, dest, _| {
                calls += 1;
                fs::write(dest, "<html>").unwrap();
                Ok(status)
            });
            assert_eq!(calls, 1);
            assert_eq!(
                result.unwrap_err(),
                match status {
                    404 => Error::NoRelease,
                    200 => Error::InvalidRelease,
                    _ => Error::Network,
                }
            );
        }
    }

    #[test]
    fn compare_versions_by_semver_precedence_and_only_offer_stable() {
        for v in ["0.8.99", "0.9.0", "0.9.0+build.2"] {
            assert!(matches!(
                fixture(v, serde_json::json!([]), false),
                Ok(Check::Current)
            ));
        }
        for v in ["0.10.0-beta.1", "0.10", "0.10.0/other"] {
            assert_eq!(
                fixture(v, serde_json::json!([]), false).unwrap_err(),
                Error::InvalidRelease
            );
        }
    }

    fn available(portable: bool) -> Update {
        let files = serde_json::json!([{"name":ZIP,"sha256":ABC},{"name":SETUP,"sha256":ABC.to_uppercase(),"url":"https://example.invalid/"}]);
        let Check::Available(update) = fixture("0.10.0", files, portable).unwrap() else {
            panic!()
        };
        update
    }

    #[test]
    fn require_one_exact_package_and_valid_checksum() {
        for (portable, other) in [(true, SETUP), (false, ZIP)] {
            let files = serde_json::json!([{"name":other,"sha256":ABC}]);
            assert_eq!(
                fixture("0.10.0", files, portable).unwrap_err(),
                Error::MissingPackage
            );
        }
        for files in [
            serde_json::json!([{"name":ZIP,"sha256":ABC},{"name":ZIP,"sha256":ABC}]),
            serde_json::json!([{"name":ZIP,"sha256":"junk"}]),
            serde_json::json!([{"name":ZIP,"sha256":"g".repeat(64)}]),
        ] {
            assert_eq!(
                fixture("0.10.0", files, true).unwrap_err(),
                Error::MissingChecksum
            );
        }
    }

    #[test]
    fn only_verified_bytes_survive_the_download() {
        for (portable, name) in [(true, ZIP), (false, SETUP)] {
            let update = available(portable);
            assert_eq!(update.filename(), name);
            for (status, content, error) in [
                (200, "abc", None),
                (200, "bad", Some(Error::Mismatch)),
                (403, "abc", Some(Error::Network)),
                (404, "abc", Some(Error::MissingPackage)),
            ] {
                let mut dir = PathBuf::new();
                let result = update.download_with(|url, dest, limit| {
                    assert_eq!(
                        url,
                        format!("https://github.com/owner/repo/releases/download/v0.10.0/{name}")
                    );
                    assert_eq!(limit, PACKAGE_LIMIT);
                    assert!(dest.ends_with("download.part"));
                    dir = dest.parent().unwrap().to_owned();
                    assert!(!dir.join(name).exists());
                    fs::write(dest, content).unwrap();
                    Ok(status)
                });
                if let Some(error) = error {
                    assert_eq!(result.unwrap_err(), error);
                    assert!(!dir.exists());
                } else {
                    let path = result.unwrap().keep();
                    assert_eq!(path, dir.join(name));
                    assert_eq!(fs::read(path).unwrap(), b"abc");
                    fs::remove_dir_all(dir).unwrap();
                }
            }
        }
    }
}
