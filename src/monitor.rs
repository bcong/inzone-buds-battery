//! 동글 하나와 대화하는 스레드. 연결 여부는 2초마다, 배터리는 1분마다 묻고 그 사이 오는 알림도 받는다.

use crate::protocol::{self, BATTERY, FIRMWARE, MODEL, PARTS, REPORT_SIZE, Reply};
use crate::settings::{CALL_SWITCH, DESTINATION, TOUCH, Values};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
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
/// 바뀌면 이어폰이 알려 주므로 놓친 알림을 메우는 정도로만 다시 읽는다
const SETTINGS_EVERY: Duration = Duration::from_secs(10 * 60);
/// 소리가 나지 않을 때 이어폰은 몇 초 뒤에 답하기도 한다(최대 9초까지 봤다)
const REPLY_WAIT: Duration = Duration::from_secs(12);
const TRIES: u8 = 2;

#[derive(Debug)]
pub enum Event {
    Reply(Reply),
    /// 이어폰이 배터리 질문에 답하지 않음
    Silent,
    /// 이 설정을 바꾸지 못함
    Refused(u8),
    /// 동글이 빠졌거나 열 수 없음. 스레드는 끝난다.
    Gone,
}

/// 이어폰에 보낼 요청. 하나가 끝나야 다음 것을 보낸다.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Job {
    event: u8,
    /// 있으면 이 값으로 바꾸고, 없으면 읽는다
    value: Option<Vec<u8>>,
}

struct Waiting {
    job: Job,
    transaction: u16,
    until: Instant,
    tries: u8,
}

/// `report`가 `false`를 돌려주면 끝낸다. 돌려받은 통로로 바꿀 설정을 보낸다.
pub fn spawn(hid_path: String, report: impl Fn(Event) -> bool + Send + 'static) -> Sender<Values> {
    let (sender, changes) = channel();
    std::thread::spawn(move || {
        let _ = run(&hid_path, &changes, &report);
        report(Event::Gone);
    });
    sender
}

fn run(hid_path: &str, changes: &Receiver<Values>, report: &dyn Fn(Event) -> bool) -> Result<()> {
    let mut port = Port::open(hid_path)?;
    let mut transactions = Transactions(0x4000);
    let mut linked = None;
    let mut jobs: VecDeque<Job> = VecDeque::new();
    let mut waiting: Option<Waiting> = None;
    let mut link_due = Instant::now();
    let mut battery_due = link_due;
    let mut settings_due = link_due;
    loop {
        let now = Instant::now();
        if now >= link_due {
            port.write(&protocol::link_get(transactions.next()))?;
            link_due = now + LINK_EVERY;
        }
        for (event, value) in changes.try_iter().flatten() {
            // 아직 보내지 않은 옛 값은 버린다
            jobs.retain(|j| j.event != event || j.value.is_none());
            jobs.push_back(Job {
                event,
                value: Some(value),
            });
        }
        if linked.is_some() {
            if now >= battery_due {
                ask(&mut jobs, [BATTERY]);
                battery_due = now + BATTERY_EVERY;
            }
            if now >= settings_due {
                ask(&mut jobs, PARTS);
                ask(
                    &mut jobs,
                    [TOUCH, CALL_SWITCH, DESTINATION, FIRMWARE, MODEL],
                );
                settings_due = now + SETTINGS_EVERY;
            }
        }
        if let Some(late) = waiting.take_if(|w| now >= w.until) {
            if late.tries < TRIES {
                waiting = send(&mut port, late.job, late.tries + 1, &mut transactions)?;
            } else if !given_up(&late.job, report) {
                return Ok(());
            }
        }
        while waiting.is_none()
            && let Some(job) = jobs.pop_front()
        {
            waiting = send(&mut port, job.clone(), 1, &mut transactions)?;
            if waiting.is_none() && !given_up(&job, report) {
                return Ok(());
            }
        }
        let next = waiting.as_ref().map_or(link_due, |w| w.until.min(link_due));
        let Some(received) = port.read(next.saturating_duration_since(Instant::now()))? else {
            continue;
        };
        let Some(packet) = protocol::parse(&received) else {
            continue;
        };
        // 읽기는 늦게 온 답이나 알림이어도 되지만, 바꾸기는 바로 그 요청의 답이어야 한다
        let answered = waiting.take_if(|w| {
            packet.is_buds()
                && packet.event == w.job.event
                && (w.job.value.is_none() || packet.transaction == w.transaction)
        });
        if let Some(done) = answered.filter(|w| w.job.value.is_some()) {
            // 정말 바뀌었는지 다시 읽는다
            jobs.push_front(Job {
                event: done.job.event,
                value: None,
            });
        }
        let Some(reply) = packet.reply() else {
            continue;
        };
        if let Reply::Link(link) = &reply {
            // 한쪽만 바뀌어도 배터리와 일련번호를 새로 읽는다
            if !link.any() {
                linked = None;
                jobs.clear();
                waiting = None;
            } else if linked.replace(*link) != Some(*link) {
                battery_due = Instant::now();
                settings_due = battery_due;
            }
        }
        if !report(Event::Reply(reply)) {
            return Ok(());
        }
    }
}

/// 낮은 번호는 이어폰 알림과 INZONE Hub가 쓴다.
struct Transactions(u16);

impl Transactions {
    fn next(&mut self) -> u16 {
        self.0 = self.0.wrapping_add(1).max(0x4000);
        self.0
    }
}

fn ask<const N: usize>(jobs: &mut VecDeque<Job>, events: [u8; N]) {
    for event in events {
        let job = Job { event, value: None };
        if !jobs.contains(&job) {
            jobs.push_back(job);
        }
    }
}

/// 바꾸면 안 되는 값이면 보내지 않고 `None`
fn send(
    port: &mut Port,
    job: Job,
    tries: u8,
    transactions: &mut Transactions,
) -> Result<Option<Waiting>> {
    let transaction = transactions.next();
    let request = match &job.value {
        Some(value) => protocol::set(job.event, value, transaction),
        None => Some(protocol::get(job.event, transaction)),
    };
    let Some(request) = request else {
        return Ok(None);
    };
    port.write(&request)?;
    Ok(Some(Waiting {
        job,
        transaction,
        until: Instant::now() + REPLY_WAIT,
        tries,
    }))
}

fn given_up(job: &Job, report: &dyn Fn(Event) -> bool) -> bool {
    match job {
        Job { value: Some(_), .. } => report(Event::Refused(job.event)),
        Job { event: BATTERY, .. } => report(Event::Silent),
        _ => true,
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
