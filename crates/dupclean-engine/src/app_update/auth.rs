//! 仅在 GitHub 拒绝匿名检查或用户确认下载私有资产后读取。绝不把凭据复制回可编辑字段、日志或错误。
use std::io::{self, Write};
use zeroize::Zeroizing;

pub(super) const TOKEN_ENV: &str = "CLEARWELL_GITHUB_TOKEN";

pub(super) struct Token(Zeroizing<Vec<u8>>);

impl Token {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let value = bytes.trim_ascii();
        // curl 从 stdin 按行读取头，禁止嵌入换行或其他控制字符。
        if value.is_empty() || !value.iter().all(u8::is_ascii_graphic) {
            return None;
        }
        Some(Self(Zeroizing::new(value.to_vec())))
    }

    pub(super) fn write_header(&self, mut stdin: impl Write) -> io::Result<()> {
        stdin.write_all(b"Authorization: Bearer ")?;
        stdin.write_all(&self.0)?;
        stdin.write_all(b"\n")
    }
}

pub(super) fn load() -> Option<Token> {
    #[cfg(windows)]
    if let Some(token) = git().or_else(dpapi) {
        return Some(token);
    }
    let value = Zeroizing::new(std::env::var(TOKEN_ENV).ok()?);
    Token::parse(value.as_bytes())
}

#[cfg(windows)]
fn git() -> Option<Token> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    let mut child = Command::new("git.exe")
        .args(["credential", "fill"])
        .env_remove(TOKEN_ENV)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env("GCM_INTERACTIVE", "never")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let sent = child
        .stdin
        .take()?
        .write_all(b"protocol=https\nhost=github.com\n\n");
    let output = child.wait_with_output().ok()?;
    let stdout = Zeroizing::new(output.stdout);
    if sent.is_err() || !output.status.success() {
        return None;
    }
    let password = stdout
        .split(|&b| b == b'\n')
        .find_map(|line| line.strip_prefix(b"password="))?;
    Token::parse(password)
}

#[cfg(windows)]
fn dpapi() -> Option<Token> {
    use std::path::PathBuf;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
        },
    };
    use zeroize::Zeroize;

    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    if !root.is_absolute() {
        return None;
    }
    let mut encrypted = std::fs::read(root.join("Clearwell").join("github_token.dpapi")).ok()?;
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(encrypted.len()).ok()?,
        pbData: encrypted.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: 调用期间 input 引用的缓冲区始终有效。成功后由调用者清零并释放 DPAPI 的输出。
    unsafe {
        if CryptUnprotectData(
            &input,
            null_mut(),
            null(),
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        ) == 0
            || output.pbData.is_null()
        {
            return None;
        }
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let token = Token::parse(bytes);
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        token
    }
}
