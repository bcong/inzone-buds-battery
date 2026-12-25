//! Stream Deck 플러그인이 붙는 통로. 같은 PC의 프로그램만 쓸 수 있는 이름 있는 파이프로,
//! 한 줄(JSON)을 받으면 지금 상태 한 줄로 답한다. 먼저 말을 거는 일은 없다.

use crate::app::Message;
use async_channel::Sender;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::FromRawHandle;
use std::sync::mpsc;
use std::time::Duration;
use windows::Win32::Foundation::ERROR_PIPE_CONNECTED;
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_core::{HRESULT, HSTRING, PCWSTR};

/// 개발용 빌드가 쓰고 있는 프로그램의 자리를 가져가지 않게 이름을 나눈다
const PIPE: &str = if cfg!(debug_assertions) {
    r"\\.\pipe\inzone-desk-test"
} else {
    r"\\.\pipe\inzone-desk"
};
/// 이보다 긴 줄은 이 프로그램의 플러그인이 보낸 것이 아니다
const LONGEST: u64 = 4096;
const AT_ONCE: u32 = 8;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Request {
    /// 없으면 상태만 묻는다
    pub action: Option<String>,
    /// 없으면 지금 쓰는 버즈
    pub buds: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct State {
    pub version: &'static str,
    /// 시킨 일을 하지 못한 이유
    pub error: Option<&'static str>,
    pub buds: Vec<Buds>,
}

#[derive(Debug, Serialize)]
pub struct Buds {
    pub id: String,
    pub name: String,
    /// 밝은 곳, 가운데, 그늘의 색(`#RRGGBB`). 모르면 비어 있다.
    pub colors: Vec<String>,
    pub status: String,
    pub linked: bool,
    /// 지금 Windows 소리가 나가는 버즈
    pub playing: bool,
    /// 아무것도 고르지 않은 단추가 가리키는 버즈
    pub main: bool,
    /// 왼쪽, 오른쪽, 케이스
    pub parts: Vec<Part>,
    pub noise: Option<u8>,
    pub muted: Option<bool>,
    pub volume: Option<u8>,
}

#[derive(Debug, Serialize)]
pub struct Part {
    pub percent: Option<u8>,
    pub live: bool,
    pub estimated: bool,
    pub charging: bool,
}

pub fn listen(messages: Sender<Message>) {
    std::thread::spawn(move || {
        let mut first = true;
        while let Some(pipe) = accept(first) {
            first = false;
            let messages = messages.clone();
            std::thread::spawn(move || serve(pipe, &messages));
        }
    });
}

/// 다음 손님을 기다린다. 자리를 만들 수 없으면 `None`
fn accept(first: bool) -> Option<File> {
    let name = HSTRING::from(PIPE);
    let mut open = PIPE_ACCESS_DUPLEX;
    if first {
        // 다른 프로그램이 먼저 만든 같은 이름의 통로에는 끼지 않는다
        open |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    loop {
        // SAFETY: 이름은 호출이 끝날 때까지 살아 있다. 보안 설정이 없으면 쓰기는 만든 사용자와
        // 관리자만 할 수 있고, 다른 사용자는 읽기만 되는데 물어보지 않으면 아무것도 보내지 않는다.
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                open,
                mode,
                AT_ONCE,
                16384,
                4096,
                0,
                None,
            )
        };
        if handle.is_invalid() {
            if first {
                return None;
            }
            // 자리가 다 찼으면 비기를 기다린다
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }
        // SAFETY: 방금 만든 핸들이고 다른 곳에서 닫지 않는다. File이 한 번만 닫는다.
        let pipe = unsafe { File::from_raw_handle(handle.0) };
        // SAFETY: `pipe`가 살아 있는 동안의 핸들이고, 겹쳐 쓰는 방식이 아니라 구조체가 필요 없다.
        let joined = unsafe { ConnectNamedPipe(handle, None) };
        // 만들자마자 들어온 손님은 오류로 알려 준다
        let already = HRESULT::from_win32(ERROR_PIPE_CONNECTED.0);
        match joined {
            Ok(()) => return Some(pipe),
            Err(error) if error.code() == already => return Some(pipe),
            Err(_) => {}
        }
    }
}

fn serve(pipe: File, messages: &Sender<Message>) {
    let Ok(mut answers) = pipe.try_clone() else {
        return;
    };
    let mut lines = BufReader::new(pipe);
    loop {
        let mut line = String::new();
        match lines.by_ref().take(LONGEST).read_line(&mut line) {
            Ok(size) if size > 0 && line.ends_with('\n') => {}
            _ => return,
        }
        let Ok(request) = serde_json::from_str::<Request>(&line) else {
            return;
        };
        let (reply, answer) = mpsc::sync_channel(1);
        if messages
            .send_blocking(Message::Deck(request, reply))
            .is_err()
        {
            return;
        }
        let Ok(state) = answer.recv_timeout(Duration::from_secs(5)) else {
            return;
        };
        let Ok(mut state) = serde_json::to_vec(&state) else {
            return;
        };
        state.push(b'\n');
        if answers.write_all(&state).is_err() {
            return;
        }
    }
}
