//! 外部工具（ffmpeg / ffprobe）的路径配置、按需下载安装与更新。
//!
//! - 用户可在设置里指定 ffmpeg/ffprobe 可执行文件或其所在目录；保存后检测与调用都使用该路径。
//! - 一键下载安装：从公开构建下载压缩包，按发布方提供的 SHA-256 校验后，解出 ffmpeg 与 ffprobe
//!   放到程序目录下的 tools/ffmpeg（不可写时放到应用数据目录）。不把 ffmpeg 打进安装包。
//! - 所有调用方（czkawka_core 内部与本程序预览）都以名字 "ffmpeg"/"ffprobe" 启动子进程，
//!   因此这里把解析出的目录放到进程 PATH 最前面，检测和调用自然使用同一路径。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalTool {
    Ffmpeg,
}

impl ExternalTool {
    pub fn id(self) -> &'static str {
        match self {
            ExternalTool::Ffmpeg => "ffmpeg",
        }
    }
    /// 该工具包含的可执行文件名（不含扩展名）
    pub fn programs(self) -> &'static [&'static str] {
        match self {
            ExternalTool::Ffmpeg => &["ffmpeg", "ffprobe"],
        }
    }
}

/// 目前依赖外部程序、且原来提示“请自行安装”的工具清单。
pub const EXTERNAL_TOOLS: &[ExternalTool] = &[ExternalTool::Ffmpeg];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Settings {
    /// 用户指定的路径：可执行文件或所在目录；空 = 自动查找
    #[serde(default)]
    ffmpeg_path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstalledInfo {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub archive_sha256: String,
    #[serde(default)]
    pub installed_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSource {
    Configured,
    Downloaded,
    ProgramDir,
    System,
}

#[derive(Debug, Clone)]
pub struct ToolStatus {
    pub available: bool,
    pub source: Option<ToolSource>,
    pub dir: Option<PathBuf>,
    pub configured: String,
    /// 配置了路径但该路径不可用
    pub configured_invalid: bool,
    pub version: String,
    pub installed: Option<InstalledInfo>,
    pub install_dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct DownloadSpec {
    pub archive_url: String,
    pub checksum_url: String,
    /// 在校验文件里匹配的文件名；None 表示校验文件本身就是哈希
    pub checksum_name: Option<String>,
    pub source_label: String,
    pub archive_kind: ArchiveKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    TarXz,
}

#[derive(Debug, Clone)]
pub struct InstallOutcome {
    pub version: String,
    pub dir: PathBuf,
    pub source: String,
    pub sha256: String,
    /// 更新时：下载内容与已装版本相同
    pub unchanged: bool,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateCheck {
    pub installed: bool,
    pub installed_version: String,
    pub update_available: bool,
    pub installed_sha256: String,
    pub latest_sha256: String,
    pub latest_label: String,
}

#[derive(Debug, Clone)]
pub struct ToolError {
    /// i18n 键
    pub key: &'static str,
    pub detail: String,
}

impl ToolError {
    fn new(key: &'static str, detail: impl Into<String>) -> Self {
        Self {
            key,
            detail: detail.into(),
        }
    }
}

static DOWNLOADED: AtomicU64 = AtomicU64::new(0);
static DOWNLOAD_TOTAL: AtomicU64 = AtomicU64::new(0);

/// 下载进度：(已下载字节, 总字节；总字节 0 表示未知)
pub fn download_progress() -> (u64, u64) {
    (
        DOWNLOADED.load(Ordering::Relaxed),
        DOWNLOAD_TOTAL.load(Ordering::Relaxed),
    )
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
}

fn data_dir() -> PathBuf {
    directories::ProjectDirs::from("cn", "timeroar", "dupclean")
        .map(|d| d.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".").join("dupclean-data"))
}

static CONFIG_DIR: parking_lot::Mutex<Option<PathBuf>> = parking_lot::Mutex::new(None);

/// 界面启动时告知配置目录（与 settings.json 同一目录，便携模式为程序旁 config/）。
pub fn set_config_dir(dir: PathBuf) {
    *CONFIG_DIR.lock() = Some(dir);
}

fn config_dir() -> PathBuf {
    if let Some(d) = CONFIG_DIR.lock().clone() {
        return d;
    }
    directories::ProjectDirs::from("cn", "timeroar", "dupclean")
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".").join("config"))
}

fn settings_file() -> PathBuf {
    config_dir().join("external-tools.json")
}

fn load_settings() -> Settings {
    std::fs::read_to_string(settings_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_settings(s: &Settings) -> std::io::Result<()> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir)?;
    std::fs::write(settings_file(), serde_json::to_string_pretty(s).unwrap_or_default())
}

fn dir_writable(dir: &Path) -> bool {
    std::fs::create_dir_all(dir).is_ok() && tempfile::NamedTempFile::new_in(dir).is_ok()
}

/// 下载安装目录：优先程序目录 tools/ffmpeg；程序目录不可写（如装在 Program Files）时用应用数据目录。
pub fn install_dir(tool: ExternalTool) -> PathBuf {
    if let Some(dir) = exe_dir() {
        let cand = dir.join("tools").join(tool.id());
        if cand.is_dir() && cand.join(exe_name(tool.programs()[0])).is_file() {
            return cand;
        }
        if dir_writable(&dir.join("tools")) {
            return cand;
        }
    }
    data_dir().join("tools").join(tool.id())
}

fn installed_info(dir: &Path) -> Option<InstalledInfo> {
    let data = std::fs::read(dir.join("installed.json")).ok()?;
    let info: InstalledInfo = serde_json::from_slice(&data).ok()?;
    (!info.version.is_empty()
        && !info.source.is_empty()
        && info.archive_sha256.len() == 64
        && info.archive_sha256.bytes().all(|b| b.is_ascii_hexdigit()))
    .then_some(info)
}

// tools/ffmpeg 可能是用户自行维护的目录。替换、删除前检查安装记录及目录内容。
fn check_managed_dir(dir: &Path, tool: ExternalTool) -> Result<(), ToolError> {
    let unmanaged = || ToolError::new("ext.err.unmanaged", dir.display().to_string());
    if dir.is_symlink() {
        return Err(unmanaged());
    }
    let mut entries = std::fs::read_dir(dir).map_err(|_| unmanaged())?.peekable();
    if entries.peek().is_some() && installed_info(dir).is_none() {
        return Err(unmanaged());
    }
    for entry in entries {
        let entry = entry.map_err(|_| unmanaged())?;
        let name = entry.file_name();
        let known = matches!(
            name.to_str(),
            Some("installed.json" | "SOURCE.txt" | "LICENSE-ffmpeg.txt")
        ) || tool.programs().iter().any(|p| name == exe_name(p).as_str());
        if !known || !entry.file_type().is_ok_and(|t| t.is_file()) {
            return Err(unmanaged());
        }
    }
    Ok(())
}

pub fn exe_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    }
}

fn run_version(path: &Path) -> Option<String> {
    let mut cmd = Command::new(path);
    hide_console(&mut cmd);
    let out = cmd.arg("-version").stdin(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut fields = text.lines().next()?.split_whitespace();
    if !fields.next()?.eq_ignore_ascii_case(path.file_stem()?.to_str()?) || fields.next()? != "version" {
        return None;
    }
    Some(fields.next()?.to_owned())
}

fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// 目录里是否同时有可运行的全部程序
fn dir_has_tool(dir: &Path, tool: ExternalTool) -> bool {
    tool.programs().iter().all(|p| {
        let f = dir.join(exe_name(p));
        f.is_file() && run_version(&f).is_some()
    })
}

/// 把用户输入解析为工具目录：可以是目录、目录/bin、或其中任一可执行文件。
pub fn resolve_configured(input: &str, tool: ExternalTool) -> Option<PathBuf> {
    let raw = input.trim().trim_matches('"').trim();
    if raw.is_empty() {
        return None;
    }
    let p = std::path::absolute(raw).ok()?;
    let mut candidates: Vec<PathBuf> = Vec::new();
    if p.is_file() {
        let name = p.file_name()?.to_str()?;
        if !tool
            .programs()
            .iter()
            .any(|stem| name.eq_ignore_ascii_case(&exe_name(stem)))
        {
            return None;
        }
        if let Some(parent) = p.parent() {
            candidates.push(parent.to_path_buf());
        }
    } else {
        candidates.push(p.clone());
        candidates.push(p.join("bin"));
    }
    candidates.into_iter().find(|d| dir_has_tool(d, tool))
}

fn original_path() -> std::ffi::OsString {
    static ORIG: std::sync::OnceLock<std::ffi::OsString> = std::sync::OnceLock::new();
    ORIG.get_or_init(|| std::env::var_os("PATH").unwrap_or_default())
        .clone()
}

#[cfg(windows)]
fn apply_path(dir: Option<&Path>) {
    let orig = original_path();
    let parts = dir.into_iter().map(Path::to_owned).chain(std::env::split_paths(&orig));
    if let Ok(joined) = std::env::join_paths(parts) {
        // SAFETY: Windows 支持多线程进程更新环境，保留应用启动时的原始 PATH。
        unsafe { std::env::set_var("PATH", joined) };
    }
}

// Unix 进程启动线程后不能安全地修改环境。只在 main 初始化时前置私有目录，
// 后续切换一条链接即可同时切换两个程序，其他命令仍从原 PATH 解析。
#[cfg(unix)]
static TOOL_BIN: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

#[cfg(unix)]
pub fn prepare_tool_path() -> std::io::Result<(tempfile::TempDir, std::ffi::OsString)> {
    let bin = tempfile::tempdir()?;
    for p in ExternalTool::Ffmpeg.programs() {
        std::os::unix::fs::symlink(Path::new("active").join(p), bin.path().join(p))?;
    }
    let orig = original_path();
    let path = std::env::join_paths(std::iter::once(bin.path().to_owned()).chain(std::env::split_paths(&orig)))
        .map_err(std::io::Error::other)?;
    TOOL_BIN
        .set(bin.path().to_owned())
        .map_err(|_| std::io::Error::other("tool path already initialized"))?;
    Ok((bin, path))
}

#[cfg(unix)]
fn apply_path(dir: Option<&Path>) {
    let Some(bin) = TOOL_BIN.get() else { return };
    let active = bin.join("active");
    if let Some(dir) = dir {
        if std::fs::read_link(&active).as_deref().ok() == Some(dir) {
            return;
        }
        let next = bin.join("next");
        if let Err(e) = std::os::unix::fs::symlink(dir, &next).and_then(|_| std::fs::rename(&next, &active)) {
            let _ = std::fs::remove_file(next);
            log::warn!("ffmpeg path: {e}");
        }
    } else {
        let _ = std::fs::remove_file(active);
    }
}

fn path_lock() -> &'static parking_lot::Mutex<()> {
    static L: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    &L
}

/// 当前生效的工具目录及来源。
pub fn locate(tool: ExternalTool) -> (Option<PathBuf>, Option<ToolSource>, bool) {
    locate_in(tool, &load_settings().ffmpeg_path, &install_dir(tool))
}

fn locate_in(tool: ExternalTool, configured: &str, managed: &Path) -> (Option<PathBuf>, Option<ToolSource>, bool) {
    let mut configured_invalid = false;
    if !configured.is_empty() {
        match resolve_configured(configured, tool) {
            Some(d) => return (Some(d), Some(ToolSource::Configured), false),
            None => configured_invalid = true,
        }
    }
    if dir_has_tool(managed, tool) {
        let src = if installed_info(managed).is_some() {
            ToolSource::Downloaded
        } else {
            ToolSource::ProgramDir
        };
        return (Some(managed.to_owned()), Some(src), configured_invalid);
    }
    if let Some(dir) = exe_dir() {
        if dir_has_tool(&dir, tool) {
            return (Some(dir), Some(ToolSource::ProgramDir), configured_invalid);
        }
    }
    // 系统 PATH 与常见安装位置（沿用原有兜底）
    let orig = original_path();
    for d in std::env::split_paths(&orig) {
        if d.is_absolute() && d != managed && dir_has_tool(&d, tool) {
            return (Some(d), Some(ToolSource::System), configured_invalid);
        }
    }
    let mut common: Vec<PathBuf> = ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin", "/opt/local/bin"]
        .iter()
        .map(PathBuf::from)
        .collect();
    if cfg!(windows) {
        common.push(PathBuf::from("C:\\ffmpeg\\bin"));
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            common.push(PathBuf::from(pf).join("ffmpeg").join("bin"));
        }
        if let Some(la) = std::env::var_os("LOCALAPPDATA") {
            common.push(PathBuf::from(la).join("Microsoft\\WinGet\\Links"));
        }
    }
    for d in common {
        if dir_has_tool(&d, tool) {
            return (Some(d), Some(ToolSource::System), configured_invalid);
        }
    }
    (None, None, configured_invalid)
}

/// 重新解析工具位置并把目录放到 PATH 最前。启动、保存设置、安装/更新完成后调用。
pub fn apply(tool: ExternalTool) -> ToolStatus {
    let _g = path_lock().lock();
    let configured = load_settings().ffmpeg_path;
    let install_dir = install_dir(tool);
    let (dir, source, configured_invalid) = locate_in(tool, &configured, &install_dir);
    apply_path(dir.as_deref());
    let version = dir
        .as_ref()
        .and_then(|d| run_version(&d.join(exe_name(tool.programs()[0]))))
        .unwrap_or_default();
    ToolStatus {
        available: dir.is_some(),
        source,
        dir,
        configured,
        configured_invalid,
        version,
        installed: installed_info(&install_dir),
        install_dir,
    }
}

pub fn apply_all() {
    for t in EXTERNAL_TOOLS {
        apply(*t);
    }
}

pub fn status(tool: ExternalTool) -> ToolStatus {
    apply(tool)
}

pub fn is_available(tool: ExternalTool) -> bool {
    apply(tool).available
}

/// 保存用户路径。空字符串表示恢复自动查找。返回保存后的状态；路径不可用时返回错误且不保存。
pub fn set_configured_path(tool: ExternalTool, input: &str) -> Result<ToolStatus, ToolError> {
    let trimmed = input.trim().trim_matches('"').trim().to_string();
    if !trimmed.is_empty() && resolve_configured(&trimmed, tool).is_none() {
        return Err(ToolError::new("ext.err.bad_path", trimmed));
    }
    let mut s = load_settings();
    s.ffmpeg_path = trimmed;
    save_settings(&s).map_err(|e| ToolError::new("ext.err.save", e.to_string()))?;
    Ok(apply(tool))
}

pub fn configured_path(tool: ExternalTool) -> String {
    let _ = tool;
    load_settings().ffmpeg_path
}

pub fn download_spec(tool: ExternalTool) -> Result<DownloadSpec, ToolError> {
    match tool {
        ExternalTool::Ffmpeg => {
            if cfg!(windows) {
                Ok(DownloadSpec {
                    archive_url: "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip".into(),
                    checksum_url: "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip.sha256".into(),
                    checksum_name: None,
                    source_label: "gyan.dev FFmpeg release essentials (Windows x64)".into(),
                    archive_kind: ArchiveKind::Zip,
                })
            } else if cfg!(target_os = "linux") && cfg!(target_arch = "x86_64") {
                Ok(DownloadSpec {
                    archive_url: "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-linux64-gpl-9.1.tar.xz".into(),
                    checksum_url: "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/checksums.sha256".into(),
                    checksum_name: Some("ffmpeg-n9.1-latest-linux64-gpl-9.1.tar.xz".into()),
                    source_label: "BtbN FFmpeg-Builds linux64 gpl (GitHub Releases)".into(),
                    archive_kind: ArchiveKind::TarXz,
                })
            } else {
                Err(ToolError::new("ext.err.unsupported", std::env::consts::OS))
            }
        }
    }
}

fn curl_program() -> &'static str {
    if cfg!(windows) { "curl.exe" } else { "curl" }
}

fn fetch_text(url: &str) -> Result<String, ToolError> {
    let mut cmd = Command::new(curl_program());
    hide_console(&mut cmd);
    let out = cmd
        .args([
            "-q",
            "--proto",
            "=https",
            "-fsSL",
            "--retry",
            "2",
            "--connect-timeout",
            "20",
            "--max-time",
            "120",
            "-A",
            "dupclean",
            url,
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| ToolError::new("ext.err.no_curl", e.to_string()))?;
    if !out.status.success() {
        return Err(ToolError::new(
            "ext.err.network",
            format!(
                "{url} (curl exit {}): {}",
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn parse_checksum(text: &str, name: Option<&str>) -> Option<String> {
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let Some(hash) = it.next() else { continue };
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        match name {
            None => return Some(hash.to_ascii_lowercase()),
            Some(n) => {
                let f = it.next().unwrap_or("").trim_start_matches('*');
                if f == n {
                    return Some(hash.to_ascii_lowercase());
                }
            }
        }
    }
    None
}

fn fetch_latest_checksum(spec: &DownloadSpec) -> Result<(String, String), ToolError> {
    let text = fetch_text(&spec.checksum_url)?;
    let sum = parse_checksum(&text, spec.checksum_name.as_deref())
        .ok_or_else(|| ToolError::new("ext.err.checksum_missing", spec.checksum_url.clone()))?;
    let label = spec.checksum_name.clone().unwrap_or_else(|| spec.source_label.clone());
    Ok((sum, label))
}

fn download_to(url: &str, dest: &Path) -> Result<(), ToolError> {
    let mut cmd = Command::new(curl_program());
    hide_console(&mut cmd);
    let mut child = cmd
        .args([
            "-q",
            "--proto",
            "=https",
            "-fsSL",
            "--retry",
            "2",
            "--connect-timeout",
            "20",
            "--max-time",
            "1200",
            "-A",
            "dupclean",
            "-o",
        ])
        .arg(dest)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ToolError::new("ext.err.no_curl", e.to_string()))?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut err = String::new();
                if let Some(mut s) = child.stderr.take() {
                    let _ = s.read_to_string(&mut err);
                }
                if !status.success() {
                    return Err(ToolError::new(
                        "ext.err.network",
                        format!("{url} (curl exit {}): {}", status.code().unwrap_or(-1), err.trim()),
                    ));
                }
                break;
            }
            Ok(None) => {
                if let Ok(m) = std::fs::metadata(dest) {
                    DOWNLOADED.store(m.len(), Ordering::Relaxed);
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            Err(e) => return Err(ToolError::new("ext.err.network", e.to_string())),
        }
    }
    if let Ok(m) = std::fs::metadata(dest) {
        DOWNLOADED.store(m.len(), Ordering::Relaxed);
        DOWNLOAD_TOTAL.store(m.len(), Ordering::Relaxed);
    }
    Ok(())
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// 只向固定文件名写入所需的两个程序及许可证，不展开整个压缩包。
fn extract_entry(name: &str, entry: &mut impl Read, wanted: &[String], out_dir: &Path) -> Result<(), ToolError> {
    let (parent, base) = name.rsplit_once('/').unwrap_or(("", name));
    let filename =
        if base.eq_ignore_ascii_case("LICENSE") || base.eq_ignore_ascii_case("LICENSE.txt") || base == "COPYING" {
            "LICENSE-ffmpeg.txt"
        } else if (parent.is_empty() || parent == "bin" || parent.ends_with("/bin"))
            && let Some(program) = wanted.iter().find(|w| w.eq_ignore_ascii_case(base))
        {
            program.as_str()
        } else {
            return Ok(());
        };
    let mut dst =
        std::fs::File::create(out_dir.join(filename)).map_err(|e| ToolError::new("ext.err.write", e.to_string()))?;
    std::io::copy(entry, &mut dst).map_err(|e| ToolError::new("ext.err.extract", e.to_string()))?;
    Ok(())
}

fn extract_programs(archive: &Path, kind: ArchiveKind, tool: ExternalTool, out_dir: &Path) -> Result<(), ToolError> {
    std::fs::create_dir_all(out_dir).map_err(|e| ToolError::new("ext.err.write", e.to_string()))?;
    let wanted: Vec<String> = tool.programs().iter().map(|p| exe_name(p)).collect();
    let extract_error = |e: std::io::Error| ToolError::new("ext.err.extract", e.to_string());
    let f = std::fs::File::open(archive).map_err(extract_error)?;
    match kind {
        ArchiveKind::Zip => {
            let mut zip = zip::ZipArchive::new(f).map_err(|e| ToolError::new("ext.err.extract", e.to_string()))?;
            for i in 0..zip.len() {
                let mut entry = zip
                    .by_index(i)
                    .map_err(|e| ToolError::new("ext.err.extract", e.to_string()))?;
                if entry.is_file() {
                    let name = entry.name().replace('\\', "/");
                    extract_entry(&name, &mut entry, &wanted, out_dir)?;
                }
            }
        }
        #[cfg(target_os = "linux")]
        ArchiveKind::TarXz => {
            let xz = lzma_rust2::XzReader::new(std::io::BufReader::new(f), true);
            let mut tar = tar::Archive::new(xz);
            for entry in tar.entries().map_err(extract_error)? {
                let mut entry = entry.map_err(extract_error)?;
                if entry.header().entry_type().is_file() {
                    let name = entry.path().map_err(extract_error)?.to_string_lossy().into_owned();
                    extract_entry(&name, &mut entry, &wanted, out_dir)?;
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        ArchiveKind::TarXz => return Err(ToolError::new("ext.err.unsupported", "tar.xz")),
    }
    for w in &wanted {
        if !out_dir.join(w).is_file() {
            return Err(ToolError::new("ext.err.extract", w));
        }
        make_executable(&out_dir.join(w));
    }
    Ok(())
}

fn make_executable(p: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755));
    }
    #[cfg(not(unix))]
    let _ = p;
}

/// 下载、校验、解压并替换已下载版本。install 与 update 共用；update=true 时若远端与已装相同则不替换。
pub fn install_or_update(tool: ExternalTool, update: bool) -> Result<InstallOutcome, ToolError> {
    DOWNLOADED.store(0, Ordering::Relaxed);
    DOWNLOAD_TOTAL.store(0, Ordering::Relaxed);
    let spec = download_spec(tool)?;
    let target = install_dir(tool);
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)
        .map_err(|e| ToolError::new("ext.err.write", format!("{}: {e}", parent.display())))?;
    if target.exists() {
        check_managed_dir(&target, tool)?;
    }
    let (latest, _) = fetch_latest_checksum(&spec)?;
    if update
        && let Some(c) = installed_info(&target)
        && c.archive_sha256 == latest
        && dir_has_tool(&target, tool)
    {
        return Ok(InstallOutcome {
            version: c.version,
            dir: target,
            source: spec.source_label,
            sha256: latest,
            unchanged: true,
        });
    }
    let work = tempfile::Builder::new()
        .prefix(".ffmpeg-download-")
        .tempdir_in(parent)
        .map_err(|e| ToolError::new("ext.err.write", e.to_string()))?;
    let archive = work.path().join(if spec.archive_kind == ArchiveKind::Zip {
        "pkg.zip"
    } else {
        "pkg.tar.xz"
    });
    download_to(&spec.archive_url, &archive)?;
    let result = install_archive(tool, &spec, &archive, &latest, &target, work)?;
    apply(tool);
    Ok(result)
}

fn install_archive(
    tool: ExternalTool,
    spec: &DownloadSpec,
    archive: &Path,
    latest: &str,
    target: &Path,
    work: tempfile::TempDir,
) -> Result<InstallOutcome, ToolError> {
    let actual = sha256_file(archive).map_err(|e| ToolError::new("ext.err.extract", e.to_string()))?;
    if actual != latest {
        return Err(ToolError::new(
            "ext.err.checksum_mismatch",
            format!("{actual} != {latest}"),
        ));
    }
    let staged = work.path().join("staged");
    extract_programs(archive, spec.archive_kind, tool, &staged)?;
    let version = run_version(&staged.join(exe_name(tool.programs()[0])))
        .ok_or_else(|| ToolError::new("ext.err.not_runnable", staged.display().to_string()))?;
    for p in &tool.programs()[1..] {
        if run_version(&staged.join(exe_name(p))).is_none() {
            return Err(ToolError::new("ext.err.not_runnable", p.to_string()));
        }
    }
    let info = InstalledInfo {
        version: version.clone(),
        source: format!("{} <{}>", spec.source_label, spec.archive_url),
        archive_sha256: actual.clone(),
        installed_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
    };
    let metadata = serde_json::to_vec_pretty(&info).map_err(|e| ToolError::new("ext.err.write", e.to_string()))?;
    std::fs::write(staged.join("installed.json"), metadata)
        .map_err(|e| ToolError::new("ext.err.write", e.to_string()))?;
    let note = format!(
        "source: {}\nurl: {}\nsha256: {}\nlicense: see LICENSE-ffmpeg.txt and docs/THIRD_PARTY.md\n",
        spec.source_label, spec.archive_url, actual
    );
    std::fs::write(staged.join("SOURCE.txt"), note).map_err(|e| ToolError::new("ext.err.write", e.to_string()))?;

    // 下载期间目录可能发生变化，替换前重新确认。若回滚也失败，保留备份并告知路径。
    let backup = work.path().join("previous");
    let had_old = target.exists();
    if had_old {
        check_managed_dir(target, tool)?;
        std::fs::rename(target, &backup)
            .map_err(|e| ToolError::new("ext.err.replace", format!("{}: {e}", target.display())))?;
    }
    if let Err(e) = std::fs::rename(&staged, target) {
        if had_old && let Err(restore) = std::fs::rename(&backup, target) {
            let _ = work.keep();
            return Err(ToolError::new(
                "ext.err.replace",
                format!("{e} · {}: {restore}", backup.display()),
            ));
        }
        return Err(ToolError::new("ext.err.replace", e.to_string()));
    }
    Ok(InstallOutcome {
        version,
        dir: target.to_owned(),
        source: spec.source_label.clone(),
        sha256: actual,
        unchanged: false,
    })
}

pub fn check_update(tool: ExternalTool) -> Result<UpdateCheck, ToolError> {
    let spec = download_spec(tool)?;
    let (latest, label) = fetch_latest_checksum(&spec)?;
    Ok(compare_download(tool, &install_dir(tool), latest, label))
}

fn compare_download(tool: ExternalTool, target: &Path, latest: String, label: String) -> UpdateCheck {
    let info = installed_info(target);
    let have_files = tool.programs().iter().all(|p| target.join(exe_name(p)).is_file());
    let installed_sha = info.as_ref().map(|i| i.archive_sha256.clone()).unwrap_or_default();
    UpdateCheck {
        installed: info.is_some() && have_files,
        update_available: !(info.is_some() && have_files && installed_sha == latest),
        installed_version: info.map(|i| i.version).unwrap_or_default(),
        installed_sha256: installed_sha,
        latest_sha256: latest,
        latest_label: label,
    }
}

/// 删除本程序下载安装的版本（不动用户自己安装的 ffmpeg）。
pub fn remove_downloaded(tool: ExternalTool) -> Result<ToolStatus, ToolError> {
    remove_managed_dir(&install_dir(tool), tool)?;
    Ok(apply(tool))
}

fn remove_managed_dir(dir: &Path, tool: ExternalTool) -> Result<(), ToolError> {
    if dir.is_dir() {
        check_managed_dir(dir, tool)?;
        std::fs::remove_dir_all(dir).map_err(|e| ToolError::new("ext.err.replace", e.to_string()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn checksum_parsing() {
        assert_eq!(
            parse_checksum(
                "ABCDEF0000000000000000000000000000000000000000000000000000000000\n",
                None
            )
            .unwrap()
            .len(),
            64
        );
        let list = "aa  x\n7e24debb2a3269f2523c8d5f975ad4fb6cba1eb3d629a9b74ca0a09715620dae  ffmpeg-master-latest-win64-gpl.zip\n";
        assert!(
            parse_checksum(list, Some("ffmpeg-master-latest-win64-gpl.zip"))
                .unwrap()
                .starts_with("7e24")
        );
        assert!(parse_checksum(list, Some("nope.zip")).is_none());
        assert!(parse_checksum(&"x".repeat(64), None).is_none());
        assert!(parse_checksum(&"a".repeat(63), None).is_none());
    }

    #[test]
    fn sha256_known_value() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("sample.zip");
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(
            sha256_file(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    fn sample_zip(path: &Path, version: &str, programs: &[&str]) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for p in programs {
            zip.start_file(format!("ffmpeg-{version}/bin/{}", exe_name(p)), options)
                .unwrap();
            writeln!(zip, "#!/bin/sh\necho {p} version {version}").unwrap();
        }
        zip.start_file("ffmpeg/LICENSE.txt", options).unwrap();
        zip.write_all(b"license").unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn zip_requires_both_programs_and_skips_unrelated_files() {
        let tmp = tempfile::tempdir().unwrap();
        let tool = ExternalTool::Ffmpeg;
        let archive = tmp.path().join("sample.zip");
        let stage = tmp.path().join("stage");
        sample_zip(&archive, "1", &["ffmpeg", "ffplay"]);
        assert_eq!(
            extract_programs(&archive, ArchiveKind::Zip, tool, &stage)
                .unwrap_err()
                .key,
            "ext.err.extract"
        );
        assert!(!stage.join(exe_name("ffplay")).exists());
        assert!(stage.join("LICENSE-ffmpeg.txt").is_file());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn linux_package_extracts_only_the_tools_and_license_without_system_xz() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("sample.tar.xz");
        let xz = lzma_rust2::XzWriter::new(
            std::fs::File::create(&path).unwrap(),
            lzma_rust2::XzOptions::with_preset(0),
        )
        .unwrap();
        let mut tar = tar::Builder::new(xz);
        for name in ["bin/ffmpeg", "bin/ffprobe", "bin/ffplay", "LICENSE", "doc/ffprobe"] {
            let mut header = tar::Header::new_gnu();
            header.set_size(name.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, format!("release/{name}"), name.as_bytes())
                .unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
        let stage = tmp.path().join("staged");
        extract_programs(&path, ArchiveKind::TarXz, ExternalTool::Ffmpeg, &stage).unwrap();
        assert_eq!(std::fs::read_dir(&stage).unwrap().count(), 3);
        assert_eq!(std::fs::read_to_string(stage.join("ffmpeg")).unwrap(), "bin/ffmpeg");
        assert_eq!(std::fs::read_to_string(stage.join("ffprobe")).unwrap(), "bin/ffprobe");
        assert_eq!(
            std::fs::read_to_string(stage.join("LICENSE-ffmpeg.txt")).unwrap(),
            "LICENSE"
        );
    }

    #[test]
    fn removal_preserves_unmanaged_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("ffmpeg");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join(exe_name("ffmpeg")), b"manual").unwrap();
        std::fs::write(dir.join("installed.json"), "{}").unwrap();
        assert_eq!(
            remove_managed_dir(&dir, ExternalTool::Ffmpeg).unwrap_err().key,
            "ext.err.unmanaged"
        );
        assert_eq!(std::fs::read(dir.join(exe_name("ffmpeg"))).unwrap(), b"manual");
    }

    #[cfg(unix)]
    #[test]
    fn verified_install_update_and_removal_preserve_old_copy_on_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let tool = ExternalTool::Ffmpeg;
        let target = tmp.path().join("tools with spaces");
        let archive = tmp.path().join("sample.zip");
        let spec = DownloadSpec {
            archive_url: "sample.zip".into(),
            checksum_url: String::new(),
            checksum_name: None,
            source_label: "test".into(),
            archive_kind: ArchiveKind::Zip,
        };
        let install = |sha: &str| {
            install_archive(
                tool,
                &spec,
                &archive,
                sha,
                &target,
                tempfile::tempdir_in(tmp.path()).unwrap(),
            )
        };
        sample_zip(&archive, "1", &["ffmpeg", "ffprobe", "ffplay"]);
        let first = sha256_file(&archive).unwrap();
        assert_eq!(install(&first).unwrap().version, "1");
        assert!(!target.join("ffplay").exists());
        let check = compare_download(tool, &target, first.clone(), "test".into());
        assert!(check.installed && !check.update_available);
        assert_eq!(check.installed_version, "1");

        sample_zip(&archive, "2", &["ffmpeg"]);
        assert_eq!(install(&first).unwrap_err().key, "ext.err.checksum_mismatch");
        assert_eq!(
            install(&sha256_file(&archive).unwrap()).unwrap_err().key,
            "ext.err.extract"
        );
        assert_eq!(run_version(&target.join("ffmpeg")).unwrap(), "1");

        sample_zip(&archive, "2", tool.programs());
        let second = sha256_file(&archive).unwrap();
        assert!(compare_download(tool, &target, second.clone(), "test".into()).update_available);
        assert_eq!(install(&second).unwrap().version, "2");
        assert_eq!(installed_info(&target).unwrap().archive_sha256, second);
        assert_eq!(run_version(&target.join("ffprobe")).unwrap(), "2");
        let manual = target.join("my-file.txt");
        std::fs::write(&manual, "keep").unwrap();
        assert_eq!(install(&second).unwrap_err().key, "ext.err.unmanaged");
        assert_eq!(remove_managed_dir(&target, tool).unwrap_err().key, "ext.err.unmanaged");
        assert_eq!(std::fs::read_to_string(&manual).unwrap(), "keep");
        std::fs::remove_file(manual).unwrap();
        remove_managed_dir(&target, tool).unwrap();
        assert!(!target.exists());
    }

    #[cfg(unix)]
    #[test]
    fn configured_bin_precedes_download_and_missing_probe_falls_back() {
        let tmp = tempfile::tempdir().unwrap();
        let tool = ExternalTool::Ffmpeg;
        let dir = tmp.path().join("指定 路径");
        let bin = dir.join("bin");
        let managed = tmp.path().join("managed");
        let archive = tmp.path().join("sample.zip");
        sample_zip(&archive, "1", tool.programs());
        for d in [&bin, &managed] {
            extract_programs(&archive, ArchiveKind::Zip, tool, d).unwrap();
        }
        let chosen = dir.to_str().unwrap();
        assert_eq!(
            locate_in(tool, chosen, &managed),
            (Some(bin.clone()), Some(ToolSource::Configured), false)
        );
        assert_eq!(
            resolve_configured(bin.join("ffprobe").to_str().unwrap(), tool),
            Some(bin.clone())
        );
        assert!(resolve_configured(bin.join("LICENSE-ffmpeg.txt").to_str().unwrap(), tool).is_none());
        std::fs::remove_file(bin.join("ffprobe")).unwrap();
        assert!(resolve_configured(chosen, tool).is_none());
        let (fallback, _, invalid) = locate_in(tool, chosen, &managed);
        assert!(invalid);
        assert_eq!(fallback, Some(managed));
    }

    #[test]
    fn configured_dir_or_file() {
        let tmp = tempfile::tempdir().unwrap();
        let tool = ExternalTool::Ffmpeg;
        assert!(resolve_configured(tmp.path().to_str().unwrap(), tool).is_none());
        // 用系统 ffmpeg 复制进来（测试机有 /usr/bin/ffmpeg 时）
        let sys = Path::new("/usr/bin/ffmpeg");
        if sys.is_file() && Path::new("/usr/bin/ffprobe").is_file() {
            for p in tool.programs() {
                std::fs::copy(format!("/usr/bin/{p}"), tmp.path().join(exe_name(p))).unwrap();
            }
            assert_eq!(
                resolve_configured(tmp.path().to_str().unwrap(), tool).as_deref(),
                Some(tmp.path())
            );
            let f = tmp.path().join("ffmpeg");
            assert_eq!(
                resolve_configured(f.to_str().unwrap(), tool).as_deref(),
                Some(tmp.path())
            );
            let quoted = format!("\"{}\"", f.display());
            assert_eq!(resolve_configured(&quoted, tool).as_deref(), Some(tmp.path()));
        }
    }
}
