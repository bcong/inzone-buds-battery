//! GitHub Releases에서 새 버전을 찾아 받고, 지금 실행 파일과 바꾼다.

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows_core::{HSTRING, Owned, PCWSTR, w};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/bcong/inzone-desk/releases/latest";
/// 받을 파일은 이 계정의 릴리스에 있는 것만 믿는다.
const TRUSTED: &str = "https://github.com/bcong/";
/// 가장 새 릴리스의 Stream Deck 플러그인
pub const PLUGIN: &str = "https://github.com/bcong/inzone-desk/releases/latest/download/com.bcong.inzone-desk.streamDeckPlugin";
const FILE: &str = "inzone-desk.exe";
const LARGEST: usize = 64 << 20;

/// 옛 프로그램이 끝나기를 기다리라는 인자. 뒤에 프로세스 번호가 온다.
const AFTER: &str = "--after";
/// 창 없이 작업 표시줄 아이콘만 띄우라는 인자
pub const HIDDEN: &str = "--hidden";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    url: String,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    Idle,
    Checking,
    Latest,
    Available(Release),
    Installing(String),
    /// 실행 파일을 바꿔 두어 다시 켜면 이 버전이 된다
    Ready(String),
    Failed(String),
}

#[derive(Deserialize)]
struct Found {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
    browser_download_url: String,
}

/// 지금보다 새 버전이 있으면 준다.
pub fn latest() -> Result<Option<Release>> {
    let json = get(&latest_url(), 1 << 20)?;
    newer(&json, VERSION)
}

fn newer(json: &[u8], now: &str) -> Result<Option<Release>> {
    let found: Found = serde_json::from_slice(json).context("릴리스 정보를 읽을 수 없습니다")?;
    let version = found.tag_name.trim_start_matches('v');
    let next = numbers(version).context("릴리스 버전을 읽을 수 없습니다")?;
    if Some(next) <= numbers(now) {
        return Ok(None);
    }
    let asset = found.assets.into_iter().find(|a| a.name == FILE);
    let asset = asset.context("릴리스에 실행 파일이 없습니다")?;
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .context("릴리스에 확인값이 없습니다")?;
    Ok(Some(Release {
        version: version.to_owned(),
        sha256: sha256.to_ascii_lowercase(),
        url: asset.browser_download_url,
    }))
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

/// 새 실행 파일을 받아 확인하고 지금 것과 바꾼다. 새 버전은 다시 켜야 쓰인다.
pub fn install(release: &Release) -> Result<()> {
    ensure!(
        release.url.starts_with(TRUSTED) || test_host().is_some(),
        "모르는 주소의 파일입니다"
    );
    let bytes = get(&release.url, LARGEST)?;
    ensure!(
        bytes.starts_with(b"MZ") && sha256(&bytes)? == release.sha256,
        "받은 파일이 원본과 다릅니다"
    );
    replace(&std::env::current_exe()?, &bytes)
}

/// 실행 중인 파일은 지울 수 없지만 이름은 바꿀 수 있다.
fn replace(exe: &Path, bytes: &[u8]) -> Result<()> {
    let (new, old) = (beside(exe, "new"), beside(exe, "old"));
    std::fs::write(&new, bytes).context("프로그램 폴더에 쓸 수 없습니다")?;
    let _ = std::fs::remove_file(&old);
    let swapped = std::fs::rename(exe, &old).and_then(|()| {
        std::fs::rename(&new, exe).inspect_err(|_| {
            // 새 파일을 놓지 못하면 쓰던 파일을 제자리로 돌린다
            let _ = std::fs::rename(&old, exe);
        })
    });
    if swapped.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    swapped.context("실행 파일을 바꿀 수 없습니다")
}

/// `inzone-desk.exe` 옆의 `inzone-desk.exe.old`
fn beside(exe: &Path, extension: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(".");
    name.push(extension);
    name.into()
}

/// 바꿔 둔 실행 파일을 켠다. 새 프로그램은 이 프로세스가 끝나기를 기다렸다가 시작한다.
pub fn start_new(hidden: bool) -> Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args([AFTER, &std::process::id().to_string()]);
    if hidden {
        command.arg(HIDDEN);
    }
    command.creation_flags(CREATE_NO_WINDOW.0).spawn()?;
    Ok(())
}

/// 업데이트로 다시 켜졌으면 옛 프로그램이 끝나기를 기다리고, 남은 옛 파일을 지운다.
pub fn finish() {
    let mut arguments = std::env::args().skip_while(|a| a != AFTER).skip(1);
    if let Some(id) = arguments.next().and_then(|id| id.parse().ok()) {
        // SAFETY: 끝났는지 기다리는 권한만 얻고, 핸들은 Owned가 닫는다. 이미 끝났으면 열리지 않는다.
        unsafe {
            if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, id) {
                WaitForSingleObject(*Owned::new(process), 15_000);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(beside(&exe, "old"));
    }
}

/// 개발용 빌드에서만 시험 서버(`127.0.0.1:포트`)를 쓸 수 있다.
fn test_host() -> Option<String> {
    if cfg!(debug_assertions) {
        std::env::var("INZONE_UPDATE_TEST").ok()
    } else {
        None
    }
}

fn latest_url() -> String {
    test_host().map_or_else(|| LATEST.into(), |host| format!("http://{host}/latest"))
}

/// 개발용 빌드는 시험 서버를 줬을 때만 스스로 업데이트한다.
pub fn enabled() -> bool {
    !cfg!(debug_assertions) || test_host().is_some()
}

fn sha256(bytes: &[u8]) -> Result<String> {
    let mut hash = [0; 32];
    // SAFETY: Windows가 늘 제공하는 알고리즘 핸들이고, 버퍼 크기는 슬라이스가 전한다.
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut hash) }.ok()?;
    Ok(hash.iter().map(|byte| format!("{byte:02x}")).collect())
}

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self> {
        if handle.is_null() {
            return Err(windows_core::Error::from_thread()).context("인터넷에 연결할 수 없습니다");
        }
        Ok(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: null이 아닌 WinHTTP 핸들이고 여기서 한 번만 닫는다.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// 주소의 내용을 받는다. 프록시와 인증서는 Windows 설정을 따른다.
fn get(url: &str, largest: usize) -> Result<Vec<u8>> {
    let (secure, rest) = match url.split_once("://") {
        Some(("https", rest)) => (true, rest),
        Some(("http", rest)) if test_host().is_some() => (false, rest),
        _ => bail!("쓸 수 없는 주소입니다"),
    };
    let (host, path) = rest.split_once('/').context("쓸 수 없는 주소입니다")?;
    let (host, port) = match host.split_once(':') {
        Some((host, port)) => (host, port.parse()?),
        None => (host, if secure { 443 } else { 80 }),
    };
    let (host, path) = (HSTRING::from(host), HSTRING::from(format!("/{path}")));
    let flags = if secure {
        WINHTTP_FLAG_SECURE
    } else {
        WINHTTP_OPEN_REQUEST_FLAGS(0)
    };
    const OFFLINE: &str = "인터넷에 연결할 수 없습니다";
    // SAFETY: 문자열과 버퍼는 각 호출이 끝날 때까지 살아 있다. 핸들은 만든 순서의 반대로 닫힌다.
    // https에서 http로 넘어가는 것은 WinHTTP가 기본으로 막는다.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("INZONE-Desk"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000)?;
        let server = Handle::new(WinHttpConnect(session.0, &host, port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            server.0,
            w!("GET"),
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).context(OFFLINE)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).context(OFFLINE)?;
        let (mut status, mut size) = (0_u32, size_of::<u32>() as u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut size,
            std::ptr::null_mut(),
        )?;
        ensure!(status == 200, "서버가 응답하지 않습니다 ({status})");
        let mut body = Vec::new();
        let mut chunk = vec![0_u8; 64 << 10];
        loop {
            let mut read = 0;
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut read,
            )
            .context("받는 중에 연결이 끊겼습니다")?;
            if read == 0 {
                return Ok(body);
            }
            body.extend(chunk.iter().take(read as usize));
            ensure!(body.len() <= largest, "파일이 너무 큽니다");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, name: &str, digest: &str) -> Vec<u8> {
        format!(
            r#"{{"tag_name":"{tag}","assets":[{{"name":"{name}","digest":{digest},"browser_download_url":"https://github.com/bcong/x"}}]}}"#
        )
        .into_bytes()
    }

    #[test]
    fn offers_only_newer_versions() {
        let found = |tag| newer(&release(tag, FILE, r#""sha256:AB""#), "1.9.0");
        assert_eq!(found("v1.9.0").unwrap(), None);
        assert_eq!(found("v1.8.9").unwrap(), None);
        let next = found("v1.10.0").unwrap().unwrap();
        assert_eq!((&*next.version, &*next.sha256), ("1.10.0", "ab"));
        assert!(found("latest").is_err());
    }

    #[test]
    fn refuses_a_release_it_cannot_check() {
        assert!(newer(&release("v2.0.0", FILE, "null"), "1.0.0").is_err());
        assert!(newer(&release("v2.0.0", "other.exe", r#""sha256:ab""#), "1.0.0").is_err());
    }

    #[test]
    fn swaps_the_program_and_keeps_the_old_one_until_restart() {
        let folder = std::env::temp_dir().join(format!("inzone-desk-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join(FILE);
        std::fs::write(&exe, "old").unwrap();
        replace(&exe, b"new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(beside(&exe, "old")).unwrap(), b"old");
        assert!(!beside(&exe, "new").exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn hashes_like_everyone_else() {
        let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(sha256(b"").unwrap(), empty);
    }
}
