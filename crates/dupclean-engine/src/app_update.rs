//! 仅用户主动检查 Clearwell 时读取稳定版。此模块不执行安装，也不写程序目录。
use crate::{VERSION, external_tools::sha256_file};
use semver::Version;
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// 仓库公布后只在这里填 owner/repo。关于页和更新器共用，禁止填完整 URL。
pub const GITHUB_REPO: Option<&str> = None;

const SUMS: &str = "SHA256SUMS";
const METADATA_LIMIT: u64 = 2 * 1024 * 1024;
const PACKAGE_LIMIT: u64 = 512 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    NoAddress,
    NoCurl,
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
    base: String,
    filename: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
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
    fetch: impl FnOnce(&str, &Path, u64) -> Result<(), Error>,
) -> Result<Check, Error> {
    // 先判断地址，未配置时连临时文件和 curl 子进程都不创建。
    let repo = repository(config)?;
    let dir = tempfile::tempdir().map_err(|_| Error::File)?;
    let path = dir.path().join("release.json");
    fetch(
        &format!("https://api.github.com/repos/{repo}/releases/latest"),
        &path,
        METADATA_LIMIT,
    )?;
    let json = fs::read(path).map_err(|_| Error::File)?;
    let release: Release = serde_json::from_slice(&json).map_err(|_| Error::InvalidRelease)?;
    let tag = &release.tag_name;
    let latest =
        Version::parse(tag.strip_prefix('v').unwrap_or(tag)).map_err(|_| Error::InvalidRelease)?;
    let current = Version::parse(current).map_err(|_| Error::InvalidRelease)?;
    if release.draft || release.prerelease || !latest.pre.is_empty() {
        return Err(Error::InvalidRelease);
    }
    if !latest.cmp_precedence(&current).is_gt() {
        return Ok(Check::Current);
    }

    let has = |name: &str| release.assets.iter().any(|asset| asset.name == name);
    let mut candidates = [
        format!("Clearwell-{latest}-x64-setup.exe"),
        format!("Clearwell-{latest}-windows-x64-portable.zip"),
    ];
    if portable {
        candidates.reverse();
    }
    let filename = candidates
        .into_iter()
        .find(|name| has(name))
        .ok_or(Error::MissingPackage)?;
    if !has(SUMS) {
        return Err(Error::MissingChecksum);
    }
    // 只使用配置的仓库、已解析的版本标签和白名单文件名，不跟随 JSON 中指定的任意地址。
    Ok(Check::Available(Update {
        base: format!("https://github.com/{repo}/releases/download/{tag}"),
        filename,
    }))
}

impl Update {
    pub fn filename(&self) -> &str {
        &self.filename
    }

    /// 必须在用户确认后调用。校验前使用 .part，失败时连同临时目录一起清理。
    pub fn download(&self) -> Result<PathBuf, Error> {
        self.download_with(fetch)
    }

    fn download_with(
        &self,
        mut fetch: impl FnMut(&str, &Path, u64) -> Result<(), Error>,
    ) -> Result<PathBuf, Error> {
        let dir = tempfile::Builder::new()
            .prefix("Clearwell-")
            .tempdir()
            .map_err(|_| Error::File)?;
        let sums = dir.path().join(SUMS);
        fetch(&format!("{}/{SUMS}", self.base), &sums, METADATA_LIMIT)?;
        let text = fs::read_to_string(&sums).map_err(|_| Error::MissingChecksum)?;
        let expected = checksum(&text, &self.filename)?;
        let partial = dir.path().join("download.part");
        fetch(
            &format!("{}/{}", self.base, self.filename),
            &partial,
            PACKAGE_LIMIT,
        )?;
        let actual = sha256_file(&partial).map_err(|_| Error::File)?;
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(Error::Mismatch);
        }
        let path = dir.path().join(&self.filename);
        fs::rename(partial, &path).map_err(|_| Error::File)?;
        // 用户需要先退出 Clearwell，退出后仍须能手动运行安装包或解压。
        let _ = dir.keep();
        Ok(path)
    }
}

fn checksum<'a>(text: &'a str, filename: &str) -> Result<&'a str, Error> {
    let mut matches = text.lines().filter_map(|line| {
        let mut fields = line.split_ascii_whitespace();
        let hash = fields.next()?;
        let file = fields.next()?;
        (file.strip_prefix('*').unwrap_or(file) == filename && fields.next().is_none())
            .then_some(hash)
    });
    let hash = matches.next().ok_or(Error::MissingChecksum)?;
    if matches.next().is_some() || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(Error::MissingChecksum);
    }
    Ok(hash)
}

fn fetch(url: &str, dest: &Path, limit: u64) -> Result<(), Error> {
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
    let status = cmd
        .args([
            "-q",
            "-fsSL",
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
            concat!("Clearwell/", env!("CARGO_PKG_VERSION")),
            "--max-filesize",
        ])
        .arg(limit.to_string())
        .arg("--output")
        .arg(dest)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| Error::NoCurl)?;
    if !status.success() {
        return Err(Error::Network);
    }
    if fs::metadata(dest).map_err(|_| Error::File)?.len() > limit {
        return Err(Error::InvalidRelease);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const SETUP: &str = "Clearwell-0.10.0-x64-setup.exe";
    const ZIP: &str = "Clearwell-0.10.0-windows-x64-portable.zip";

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

    // 只传内存夹具，检查阶段最多调用一次（取 Release 元数据）。
    fn fixture(tag: &str, names: &[&str], portable: bool) -> Result<Check, Error> {
        let assets: Vec<_> = names
            .iter()
            .map(|n| serde_json::json!({"name": n}))
            .collect();
        let json = serde_json::json!({"tag_name": tag, "assets": assets});
        check_with(Some("owner/repo"), "0.9.0", portable, |url, dest, _| {
            assert!(url.ends_with("/releases/latest"));
            fs::write(dest, json.to_string()).unwrap();
            Ok(())
        })
    }

    #[test]
    fn compare_versions_by_semver_precedence_and_only_offer_stable() {
        for tag in ["0.8.99", "v0.9.0", "0.9.0+build.2"] {
            assert!(matches!(fixture(tag, &[], false), Ok(Check::Current)));
        }
        for tag in ["v0.10.0-beta.1", "0.10", "v0.10.0/other"] {
            assert_eq!(fixture(tag, &[], false).unwrap_err(), Error::InvalidRelease);
        }
        for (tag, portable, expected) in [("v0.10.0", false, SETUP), ("0.10.0", true, ZIP)] {
            let Check::Available(update) = fixture(tag, &[ZIP, SETUP, SUMS], portable).unwrap()
            else {
                panic!()
            };
            assert_eq!(update.filename(), expected);
            assert!(update.base.ends_with(&format!("/releases/download/{tag}")));
        }
    }

    #[test]
    fn require_both_an_exact_asset_and_its_release_manifest() {
        assert_eq!(
            fixture("v0.10.0", &[SETUP], false).unwrap_err(),
            Error::MissingChecksum
        );
        assert_eq!(
            fixture("v0.11.0", &[ZIP, SETUP, SUMS], false).unwrap_err(),
            Error::MissingPackage
        );
        assert!(matches!(
            fixture("v0.10.0", &[ZIP, SUMS], false),
            Ok(Check::Available(_))
        ));
        assert_eq!(checksum(&format!("{ABC} *{ZIP}\r\n"), ZIP), Ok(ABC));
        for invalid in [
            format!("{ABC}  {ZIP}.bak"),
            format!("{ABC}  {ZIP}\n{ABC}  {ZIP}"),
            format!("junk  {ZIP}"),
        ] {
            assert_eq!(checksum(&invalid, ZIP), Err(Error::MissingChecksum));
        }
    }

    #[test]
    fn invalid_checksum_stops_before_fetching_package() {
        let Check::Available(update) = fixture("v0.10.0", &[SETUP, SUMS], false).unwrap() else {
            panic!()
        };
        let result = update.download_with(|url, dest, _| {
            assert!(url.ends_with("/SHA256SUMS"), "不应下载未提供校验值的文件");
            fs::write(dest, format!("{ABC}  {ZIP}")).unwrap();
            Ok(())
        });
        assert_eq!(result.unwrap_err(), Error::MissingChecksum);
    }

    #[test]
    fn only_verified_bytes_survive_the_download() {
        let Check::Available(update) = fixture("v0.10.0", &[SETUP, SUMS], false).unwrap() else {
            panic!()
        };
        for content in ["bad", "abc"] {
            let mut dir = PathBuf::new();
            let result = update.download_with(|url, dest, _| {
                dir = dest.parent().unwrap().to_owned();
                assert!(!dir.join(SETUP).exists());
                if url.ends_with(SUMS) {
                    fs::write(
                        dest,
                        format!("{ABC}  {ZIP}\n{}  {SETUP}\n", ABC.to_uppercase()),
                    )
                    .unwrap();
                } else {
                    assert!(url.ends_with(SETUP));
                    fs::write(dest, content).unwrap();
                }
                Ok(())
            });
            if content == "abc" {
                let path = result.unwrap();
                assert_eq!(path, dir.join(SETUP));
                assert_eq!(fs::read(path).unwrap(), b"abc");
                fs::remove_dir_all(dir).unwrap();
            } else {
                assert_eq!(result.unwrap_err(), Error::Mismatch);
                assert!(!dir.exists());
            }
        }
    }
}
