//! 동글 하나와 대화하는 스레드. 배터리는 1분마다, 연결 여부는 2초마다 묻고 그 사이 오는 알림도 받는다.

use crate::protocol::{self, REPORT_SIZE, Reply};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
    WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_core::{Error, HSTRING, Owned, PCWSTR, Result};

const LINK_EVERY: Duration = Duration::from_secs(2);
const BATTERY_EVERY: Duration = Duration::from_secs(60);
const REPLY_WAIT: Duration = Duration::from_secs(3);

#[derive(Debug)]
pub enum Event {
    Reply(Reply),
    /// 이어폰이 배터리 질문에 답하지 않음
    Silent,
    /// 동글이 빠졌거나 열 수 없음. 스레드는 끝난다.
    Gone,
}

/// `report`가 `false`를 돌려주면 끝낸다.
pub fn spawn(hid_path: String, report: impl Fn(Event) -> bool + Send + 'static) {
    std::thread::spawn(move || {
        let _ = run(&hid_path, &report);
        report(Event::Gone);
    });
}

fn run(hid_path: &str, report: &dyn Fn(Event) -> bool) -> Result<()> {
    let mut port = Port::open(hid_path)?;
    // 낮은 번호는 이어폰 알림과 INZONE Hub가 쓴다
    let mut transaction = 0x4000_u16;
    let mut link = None;
    let mut color_known = false;
    let mut tries = 0;
    let mut link_due = Instant::now();
    let mut battery_due = link_due + Duration::from_millis(300);
    loop {
        let now = Instant::now();
        if now >= link_due {
            transaction = transaction.wrapping_add(1).max(0x4000);
            port.write(&protocol::link_get(transaction))?;
            link_due = now + LINK_EVERY;
        }
        if now >= battery_due {
            // 꺼진 것을 알고 있으면 묻지 않는다. 무선이라 한 번은 놓칠 수 있어 두 번까지 묻는다.
            if link == Some(false) || tries == 2 {
                if !report(Event::Silent) {
                    return Ok(());
                }
                tries = 0;
                battery_due = now + BATTERY_EVERY;
            } else {
                transaction = transaction.wrapping_add(1).max(0x4000);
                port.write(&protocol::battery_get(transaction))?;
                if !color_known {
                    transaction = transaction.wrapping_add(1).max(0x4000);
                    port.write(&protocol::model_get(transaction))?;
                }
                tries += 1;
                battery_due = now + REPLY_WAIT;
            }
        }
        let wait = link_due
            .min(battery_due)
            .saturating_duration_since(Instant::now());
        let Some(reply) = port.read(wait)?.and_then(|r| protocol::parse(&r)) else {
            continue;
        };
        match reply {
            Reply::Battery(_) => {
                tries = 0;
                battery_due = Instant::now() + BATTERY_EVERY;
            }
            Reply::Link(now) => {
                if link
                    .replace(now.any())
                    .is_some_and(|before| before != now.any())
                {
                    tries = 0;
                    battery_due = Instant::now();
                }
            }
            Reply::Color(_) => color_known = true,
        }
        if !report(Event::Reply(reply)) {
            return Ok(());
        }
    }
}

/// 읽기 하나를 늘 걸어 두고 그 사이에 쓸 수 있게 겹침 입출력을 쓴다.
struct Port {
    handle: Owned<HANDLE>,
    read_event: Owned<HANDLE>,
    write_event: Owned<HANDLE>,
    // 커널이 쓰는 동안 주소가 바뀌지 않도록 힙에 둔다
    pending: Box<(OVERLAPPED, [u8; REPORT_SIZE])>,
    reading: bool,
}

impl Port {
    fn open(path: &str) -> Result<Self> {
        let path = HSTRING::from(path);
        // SAFETY: 문자열은 호출 동안 살아 있고 받은 핸들은 Owned가 닫는다.
        unsafe {
            Ok(Self {
                handle: Owned::new(CreateFileW(
                    PCWSTR(path.as_ptr()),
                    (GENERIC_READ | GENERIC_WRITE).0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    None,
                )?),
                read_event: Owned::new(CreateEventW(None, true, false, None)?),
                write_event: Owned::new(CreateEventW(None, true, false, None)?),
                pending: Box::new((OVERLAPPED::default(), [0; REPORT_SIZE])),
                reading: false,
            })
        }
    }

    /// 보고서 하나를 기다린다. 시간이 지나면 `None`이고 읽기는 그대로 걸려 있다.
    fn read(&mut self, wait: Duration) -> Result<Option<[u8; REPORT_SIZE]>> {
        // SAFETY: 버퍼와 OVERLAPPED는 힙에 있고, 읽기가 걸려 있는 동안 건드리지 않으며 Drop에서 취소를 기다린다.
        unsafe {
            if !self.reading {
                let (overlapped, buffer) = &mut *self.pending;
                *buffer = [0; REPORT_SIZE];
                *overlapped = OVERLAPPED {
                    hEvent: *self.read_event,
                    ..Default::default()
                };
                started(ReadFile(*self.handle, Some(buffer), None, Some(overlapped)))?;
                self.reading = true;
            }
            let wait = u32::try_from(wait.as_millis())
                .unwrap_or(1000)
                .saturating_add(1);
            if WaitForSingleObject(*self.read_event, wait) != WAIT_OBJECT_0 {
                return Ok(None);
            }
            self.reading = false;
            GetOverlappedResult(*self.handle, &self.pending.0, &mut 0, false)?;
            Ok(Some(self.pending.1))
        }
    }

    fn write(&mut self, report: &[u8; REPORT_SIZE]) -> Result<()> {
        let mut overlapped = OVERLAPPED {
            hEvent: *self.write_event,
            ..Default::default()
        };
        // SAFETY: 쓰기가 끝나거나 취소된 것을 확인하고 돌아가므로 지역 변수가 먼저 사라지지 않는다.
        unsafe {
            started(WriteFile(
                *self.handle,
                Some(report),
                None,
                Some(&mut overlapped),
            ))?;
            if WaitForSingleObject(*self.write_event, 2000) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(*self.handle, Some(&overlapped));
            }
            GetOverlappedResult(*self.handle, &overlapped, &mut 0, true)
        }
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        if self.reading {
            // SAFETY: 걸려 있는 읽기를 취소하고 커널이 버퍼를 놓을 때까지 기다린 뒤 해제한다.
            unsafe {
                let _ = CancelIoEx(*self.handle, Some(&self.pending.0));
                let _ = GetOverlappedResult(*self.handle, &self.pending.0, &mut 0, true);
            }
        }
    }
}

fn started(result: Result<()>) -> Result<()> {
    match result {
        Err(e) if e.code() == Error::from(ERROR_IO_PENDING).code() => Ok(()),
        other => other,
    }
}
