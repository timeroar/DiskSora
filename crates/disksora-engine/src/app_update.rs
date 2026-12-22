//! 仅用户主动检查 DiskSora 时读取稳定版。此模块不执行安装，也不写程序目录。
mod auth;

use crate::{VERSION, external_tools::sha256_file};
use semver::Version;
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// 关于页和更新器共用，只允许 owner/repo，禁止填完整 URL。
pub const GITHUB_REPO: Option<&str> = Some("timeroar/DiskSora");

const SUMS: &str = "SHA256SUMS";
const METADATA_LIMIT: u64 = 2 * 1024 * 1024;
const PACKAGE_LIMIT: u64 = 512 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    NoAddress,
    NoCurl,
    AuthRequired,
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
    sums_url: String,
    package_url: String,
    authenticated: bool,
}

// 认证只在单次检查或下载内有效。测试以 () 表示已登录，无需构造凭据。
enum Auth<'a, T> {
    Anonymous,
    Release(&'a T),
    Asset(&'a T),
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
    #[serde(default)]
    id: u64,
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
    check_with(GITHUB_REPO, VERSION, portable, auth::load, fetch)
}

fn check_with<T>(
    config: Option<&str>,
    current: &str,
    portable: bool,
    login: impl FnOnce() -> Option<T>,
    mut fetch: impl FnMut(&str, &Path, u64, Auth<'_, T>) -> Result<u16, Error>,
) -> Result<Check, Error> {
    // 先判断地址，未配置时连临时文件和 curl 子进程都不创建。
    let repo = repository(config)?;
    let dir = tempfile::tempdir().map_err(|_| Error::File)?;
    let path = dir.path().join("release.json");
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let status = fetch(&url, &path, METADATA_LIMIT, Auth::Anonymous)?;
    // GitHub 也会用 404 隐藏私有仓库。只重试一次，认证后仍为 404 时提示检查正式版及访问权限。
    let authenticated = matches!(status, 401 | 403 | 404);
    let status = if authenticated {
        let token = login().ok_or(Error::AuthRequired)?;
        fetch(&url, &path, METADATA_LIMIT, Auth::Release(&token))?
    } else {
        status
    };
    if status == 404 {
        return Err(Error::NoRelease);
    }
    http_result(status)?;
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

    let find = |name: &str| release.assets.iter().find(|asset| asset.name == name);
    let filename = if portable {
        format!("{}-{latest}-windows-x64-portable.zip", crate::PRODUCT_NAME)
    } else {
        format!("{}-{latest}-x64-setup.exe", crate::PRODUCT_NAME)
    };
    let package = find(&filename).ok_or(Error::MissingPackage)?;
    let sums = find(SUMS).ok_or(Error::MissingChecksum)?;
    // 只用配置的仓库、稳定版标签、白名单文件名和数字 ID，不采用 JSON 里的 URL。
    let asset_url = |asset: &Asset| {
        if authenticated {
            if asset.id == 0 {
                return Err(Error::InvalidRelease);
            }
            Ok(format!(
                "https://api.github.com/repos/{repo}/releases/assets/{}",
                asset.id
            ))
        } else {
            Ok(format!(
                "https://github.com/{repo}/releases/download/{tag}/{}",
                asset.name
            ))
        }
    };
    Ok(Check::Available(Update {
        filename: package.name.clone(),
        sums_url: asset_url(sums)?,
        package_url: asset_url(package)?,
        authenticated,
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
        self.download_with(auth::load, fetch)
    }

    fn download_with<T>(
        &self,
        login: impl FnOnce() -> Option<T>,
        mut fetch: impl FnMut(&str, &Path, u64, Auth<'_, T>) -> Result<u16, Error>,
    ) -> Result<VerifiedPackage, Error> {
        // 确认后才重新读取登录信息，两项资产共用，用完即清零。
        let token = if self.authenticated {
            Some(login().ok_or(Error::AuthRequired)?)
        } else {
            None
        };
        let mut download = |url: &str, dest: &Path, limit| {
            let auth = token.as_ref().map_or(Auth::Anonymous, Auth::Asset);
            http_result(fetch(url, dest, limit, auth)?)
        };
        let dir = tempfile::Builder::new()
            .prefix("DiskSora-")
            .tempdir()
            .map_err(|_| Error::File)?;
        let sums = dir.path().join(SUMS);
        download(&self.sums_url, &sums, METADATA_LIMIT)?;
        let text = fs::read_to_string(&sums).map_err(|_| Error::MissingChecksum)?;
        let expected = checksum(&text, &self.filename)?;
        let partial = dir.path().join("download.part");
        download(&self.package_url, &partial, PACKAGE_LIMIT)?;
        drop(token);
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

fn http_result(status: u16) -> Result<(), Error> {
    match status {
        200..=299 => Ok(()),
        401 | 403 => Err(Error::AuthRequired),
        _ => Err(Error::Network),
    }
}

fn fetch(url: &str, dest: &Path, limit: u64, auth: Auth<'_, auth::Token>) -> Result<u16, Error> {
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
    cmd.env_remove(auth::TOKEN_ENV)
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
    let token = match auth {
        Auth::Anonymous => None,
        Auth::Release(token) => Some(token),
        Auth::Asset(token) => {
            cmd.args(["--header", "Accept: application/octet-stream"]);
            Some(token)
        }
    };
    if token.is_some() {
        // 认证头只通过 stdin 传入，避免出现在进程参数中。保留 curl 跨主机重定向的默认保护。
        cmd.args(["--header", "@-"]).stdin(Stdio::piped());
    }
    let mut child = cmd.arg(url).spawn().map_err(|_| Error::NoCurl)?;
    let sent = token.is_none_or(|token| {
        child
            .stdin
            .take()
            .is_some_and(|stdin| token.write_header(stdin).is_ok())
    });
    let output = child.wait_with_output().map_err(|_| Error::Network)?;
    if !sent || !output.status.success() {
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

    fn no_login() -> Option<()> {
        panic!("不应读取登录信息")
    }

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
            let result = check_with(config, VERSION, false, no_login, |_, _, _, _| {
                panic!("不应联网")
            });
            assert_eq!(result.unwrap_err(), Error::NoAddress);
        }
    }

    // 匿名成功时只取一次元数据，不读取登录信息。
    fn fixture(tag: &str, names: &[&str], portable: bool) -> Result<Check, Error> {
        let assets: Vec<_> = names
            .iter()
            .map(|n| serde_json::json!({"name": n}))
            .collect();
        let json = serde_json::json!({"tag_name": tag, "assets": assets});
        check_with(
            Some("owner/repo"),
            "0.9.0",
            portable,
            no_login,
            |url, dest, limit, auth| {
                assert!(matches!(auth, Auth::Anonymous));
                assert_eq!(
                    url,
                    "https://api.github.com/repos/owner/repo/releases/latest"
                );
                assert_eq!(limit, METADATA_LIMIT);
                fs::write(dest, json.to_string()).unwrap();
                Ok(200)
            },
        )
    }

    #[test]
    fn only_anonymous_access_denials_request_login() {
        for status in [401, 403, 404] {
            let mut calls = 0;
            let result = check_with(
                GITHUB_REPO,
                VERSION,
                false,
                || None::<()>,
                |_, _, _, auth| {
                    calls += 1;
                    assert!(matches!(auth, Auth::Anonymous));
                    Ok(status)
                },
            );
            assert_eq!(result.unwrap_err(), Error::AuthRequired);
            assert_eq!(calls, 1);
        }
        for response in [Ok(302), Ok(429), Ok(500), Err(Error::Network)] {
            let mut response = Some(response);
            let result = check_with(GITHUB_REPO, VERSION, false, no_login, |_, _, _, _| {
                response.take().unwrap()
            });
            assert_eq!(result.unwrap_err(), Error::Network);
        }
    }

    #[test]
    fn authenticated_retry_distinguishes_denied_access_from_other_errors() {
        for (initial, retry, expected) in [
            (401, 401, Error::AuthRequired),
            (403, 403, Error::AuthRequired),
            (404, 404, Error::NoRelease),
            (404, 503, Error::Network),
        ] {
            let mut calls = 0;
            let result = check_with(
                GITHUB_REPO,
                VERSION,
                false,
                || Some(()),
                |_, _, _, auth| {
                    calls += 1;
                    match (calls, auth) {
                        (1, Auth::Anonymous) => Ok(initial),
                        (2, Auth::Release(_)) => Ok(retry),
                        _ => panic!("意外请求"),
                    }
                },
            );
            assert_eq!(result.unwrap_err(), expected);
            assert_eq!(calls, 2);
        }
    }

    fn private_fixture(assets: serde_json::Value) -> Result<Check, Error> {
        let json = serde_json::json!({"tag_name": "v0.10.0", "assets": assets});
        let mut calls = 0;
        check_with(
            Some("owner/repo"),
            "0.9.0",
            true,
            || Some(()),
            |url, dest, limit, auth| {
                assert_eq!(
                    url,
                    "https://api.github.com/repos/owner/repo/releases/latest"
                );
                assert_eq!(limit, METADATA_LIMIT);
                calls += 1;
                match (calls, auth) {
                    (1, Auth::Anonymous) => Ok(404),
                    (2, Auth::Release(_)) => {
                        fs::write(dest, json.to_string()).unwrap();
                        Ok(200)
                    }
                    _ => panic!("意外请求"),
                }
            },
        )
    }

    #[test]
    fn private_download_requires_login_and_uses_both_asset_ids() {
        let Check::Available(update) = private_fixture(serde_json::json!([
            {"name": SETUP, "id": 1},
            {"name": ZIP, "id": 5000000000_u64, "browser_download_url": "https://example.invalid/"},
            {"name": SUMS, "id": 3, "url": "https://example.invalid/"}
        ]))
        .unwrap() else {
            panic!()
        };
        assert_eq!(update.filename(), ZIP);
        let result = update.download_with(|| None::<()>, |_, _, _, _| panic!("不应匿名回退"));
        assert_eq!(result.unwrap_err(), Error::AuthRequired);

        let mut calls = 0;
        let path = update
            .download_with(
                || Some(()),
                |url, dest, limit, auth| {
                    assert!(matches!(auth, Auth::Asset(_)));
                    calls += 1;
                    if calls == 1 {
                        assert_eq!(
                            url,
                            "https://api.github.com/repos/owner/repo/releases/assets/3"
                        );
                        assert_eq!(limit, METADATA_LIMIT);
                        fs::write(dest, format!("{ABC}  {ZIP}\n")).unwrap();
                    } else {
                        assert_eq!(
                            url,
                            "https://api.github.com/repos/owner/repo/releases/assets/5000000000"
                        );
                        assert_eq!(limit, PACKAGE_LIMIT);
                        assert!(dest.ends_with("download.part"));
                        fs::write(dest, b"abc").unwrap();
                    }
                    Ok(200)
                },
            )
            .unwrap();
        assert_eq!(calls, 2);
        let path = path.keep();
        assert!(path.ends_with(ZIP));
        assert_eq!(fs::read(&path).unwrap(), b"abc");
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn private_assets_cannot_fall_back_to_public_urls_without_ids() {
        for assets in [
            serde_json::json!([{"name": ZIP}, {"name": SUMS, "id": 2}]),
            serde_json::json!([{"name": ZIP, "id": 1}, {"name": SUMS, "id": 0}]),
        ] {
            assert_eq!(private_fixture(assets).unwrap_err(), Error::InvalidRelease);
        }
    }

    #[test]
    fn denied_private_package_is_discarded_even_if_its_bytes_match() {
        let Check::Available(update) = private_fixture(serde_json::json!([
            {"name": ZIP, "id": 1}, {"name": SUMS, "id": 2}
        ]))
        .unwrap() else {
            panic!()
        };
        for (status, expected) in [
            (401, Error::AuthRequired),
            (403, Error::AuthRequired),
            (404, Error::Network),
        ] {
            let mut dir = PathBuf::new();
            let result = update.download_with(
                || Some(()),
                |_, dest, _, auth| {
                    assert!(matches!(auth, Auth::Asset(_)));
                    if dest.ends_with(SUMS) {
                        fs::write(dest, format!("{ABC}  {ZIP}")).unwrap();
                        return Ok(200);
                    }
                    dir = dest.parent().unwrap().to_owned();
                    fs::write(dest, b"abc").unwrap();
                    Ok(status)
                },
            );
            assert_eq!(result.unwrap_err(), expected);
            assert!(!dir.exists());
        }
    }

    #[test]
    fn stable_tag_cannot_override_draft_or_prerelease_flags() {
        for flag in ["draft", "prerelease"] {
            let json = serde_json::json!({"tag_name": "v0.10.0", "assets": [], (flag): true});
            let result = check_with(GITHUB_REPO, "0.9.0", false, no_login, |_, dest, _, _| {
                fs::write(dest, json.to_string()).unwrap();
                Ok(200)
            });
            assert_eq!(result.unwrap_err(), Error::InvalidRelease);
        }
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
            let base = format!("https://github.com/owner/repo/releases/download/{tag}");
            assert_eq!(update.package_url, format!("{base}/{expected}"));
            assert_eq!(update.sums_url, format!("{base}/{SUMS}"));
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
        for (portable, other) in [(true, SETUP), (false, ZIP)] {
            assert_eq!(
                fixture("v0.10.0", &[other, SUMS], portable).unwrap_err(),
                Error::MissingPackage
            );
        }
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
        let result = update.download_with(no_login, |url, dest, _, auth| {
            assert!(matches!(auth, Auth::Anonymous));
            assert!(url.ends_with("/SHA256SUMS"), "不应下载未提供校验值的文件");
            fs::write(dest, format!("{ABC}  {ZIP}")).unwrap();
            Ok(200)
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
            let result = update.download_with(no_login, |url, dest, _, auth| {
                assert!(matches!(auth, Auth::Anonymous));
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
                Ok(200)
            });
            if content == "abc" {
                let path = result.unwrap().keep();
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
