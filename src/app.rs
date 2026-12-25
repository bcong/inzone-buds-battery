//! 동글들의 현재 상태를 모아 화면에 보일 줄을 만들고, 연결된 버즈로 소리를 돌린다.

use crate::audio;
use crate::dongles::{self, Dongle};
use crate::drain::Reading;
use crate::monitor::{self, Event};
use crate::protocol::{Levels, Link, Reply};
use crate::store::{Known, Saved};
use crate::view::{self, View};
use async_channel::Sender;
use gpui_kit::*;
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

pub enum Message {
    Scanned(Vec<Dongle>),
    /// 몇 번째로 연 동글인지와 함께 온다. 다시 꽂은 뒤 늦게 온 옛 소식을 거른다.
    Dongle(u64, Event),
    Toggle,
    Show,
    /// 창에서 오른쪽 클릭
    WindowMenu,
    Menu(MenuAction),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    Toggle,
    OnTop(bool),
    AutoSwitch(bool),
    Autostart(bool),
    Quit,
}

struct Connected {
    session: u64,
    dongle: Dongle,
    link: Option<Link>,
    now: Option<Levels>,
    checked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub usb_id: String,
    pub name: String,
    pub color: Option<(&'static str, u32)>,
    pub status: String,
    pub buds: [Cell; 2],
    pub case: Cell,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub part: &'static str,
    pub percent: Option<u8>,
    /// 지금 값이면 참, 마지막으로 받아 둔 값이면 거짓
    pub live: bool,
    pub charging: bool,
    pub note: String,
}

pub struct Battery {
    pub saved: Saved,
    pub rows: Vec<Row>,
    connected: Vec<Connected>,
    sessions: u64,
    unsaved: bool,
    messages: Sender<Message>,
    window: Option<WindowHandle<View>>,
    opening: Option<Task<()>>,
}

impl Battery {
    pub fn new(messages: Sender<Message>) -> Self {
        let scanned = messages.clone();
        std::thread::spawn(move || {
            while scanned
                .send_blocking(Message::Scanned(dongles::find()))
                .is_ok()
            {
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        Self {
            saved: Saved::load(),
            rows: Vec::new(),
            connected: Vec::new(),
            sessions: 0,
            unsaved: false,
            messages,
            window: None,
            opening: None,
        }
    }

    pub fn messages(&self) -> &Sender<Message> {
        &self.messages
    }

    pub fn scanned(&mut self, found: Vec<Dongle>, cx: &mut Context<Self>) {
        // 이름이나 출력 장치만 바뀌었으면 연결은 그대로 두고 정보만 바꾼다
        self.connected
            .retain(|c| found.iter().any(|d| d.hid_path == c.dongle.hid_path));
        for dongle in found {
            match self
                .connected
                .iter_mut()
                .find(|c| c.dongle.hid_path == dongle.hid_path)
            {
                Some(known) => known.dongle = dongle,
                None => self.connect(dongle),
            }
        }
        if std::mem::take(&mut self.unsaved) {
            self.saved.save();
        }
        self.refresh(cx);
    }

    fn connect(&mut self, dongle: Dongle) {
        self.sessions += 1;
        let session = self.sessions;
        let messages = self.messages.clone();
        monitor::spawn(dongle.hid_path.clone(), move |event| {
            messages
                .send_blocking(Message::Dongle(session, event))
                .is_ok()
        });
        self.connected.push(Connected {
            session,
            dongle,
            link: None,
            now: None,
            checked: false,
        });
    }

    pub fn received(&mut self, session: u64, event: Event, cx: &mut Context<Self>) {
        let Some(at) = self.connected.iter().position(|c| c.session == session) else {
            return;
        };
        let one = &mut self.connected[at];
        let known = self
            .saved
            .dongles
            .entry(one.dongle.usb_id.clone())
            .or_default();
        match event {
            // 다음 확인 때 꽂혀 있으면 새로 연다
            Event::Gone => {
                self.connected.remove(at);
            }
            Event::Silent => {
                one.now = None;
                one.checked = true;
            }
            Event::Reply(Reply::Color(color)) => {
                known.color = Some(color);
                self.unsaved = true;
            }
            Event::Reply(Reply::Battery(levels)) => {
                one.now = Some(levels);
                one.checked = true;
                remember(known, levels);
                self.unsaved = true;
            }
            Event::Reply(Reply::Link(link)) => {
                let before = one.link.replace(link).map(Link::any);
                if !link.any() {
                    one.now = None;
                    one.checked = true;
                }
                if before != Some(link.any()) {
                    let endpoint = one.dongle.endpoint.clone();
                    self.follow(endpoint, before, link.any());
                }
            }
        }
        self.refresh(cx);
    }

    /// 버즈가 연결되거나 끊기면 Windows 기본 출력을 맞춘다.
    fn follow(&self, endpoint: Option<String>, before: Option<bool>, now: bool) {
        // 막 켰을 때는 모든 동글이 첫 대답을 한 뒤에 판단한다
        let waiting = before.is_none() && self.connected.iter().any(|c| c.link.is_none());
        let Some(changed) = endpoint.filter(|_| self.saved.auto_switch && !waiting) else {
            return;
        };
        let buds: BTreeMap<String, bool> = self
            .connected
            .iter()
            .filter_map(|c| Some((c.dongle.endpoint.clone()?, c.link.is_some_and(Link::any))))
            .collect();
        let current = audio::default_output();
        if let Some(target) = audio::target(&changed, before, now, &buds, current.as_deref()) {
            let _ = audio::switch_to(&target, &buds);
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let output = audio::default_output();
        self.connected.sort_by_key(|c| {
            let name = c.dongle.sound_name.clone();
            (name.is_none(), name, c.dongle.usb_id.clone())
        });
        let nothing = Known::default();
        let rows: Vec<Row> = self
            .connected
            .iter()
            .enumerate()
            .map(|(i, one)| {
                let known = self
                    .saved
                    .dongles
                    .get(&one.dongle.usb_id)
                    .unwrap_or(&nothing);
                let same = |c: &&Connected| c.dongle.sound_name == one.dongle.sound_name;
                let unique = self.connected.iter().filter(same).count() == 1;
                let name = known
                    .name
                    .clone()
                    .or(one.dongle.sound_name.clone().filter(|_| unique))
                    .unwrap_or_else(|| format!("버즈 {}", i + 1));
                let playing = output.is_some() && one.dongle.endpoint == output;
                row(one, known, name, playing)
            })
            .collect();
        if rows != self.rows {
            self.rows = rows;
            cx.notify();
        }
    }

    pub fn tooltip(&self) -> String {
        let line = |row: &Row| {
            let part = |c: &Cell| Some(format!("{} {}%", c.part, c.percent.filter(|_| c.live)?));
            let parts: Vec<String> = row
                .buds
                .iter()
                .chain([&row.case])
                .filter_map(part)
                .collect();
            let text = if parts.is_empty() {
                row.status.clone()
            } else {
                parts.join(" ")
            };
            format!("{}: {text}", row.name)
        };
        let lines: Vec<String> = self.rows.iter().map(line).collect();
        if lines.is_empty() {
            "INZONE Buds 동글 없음".into()
        } else {
            lines.join("\n")
        }
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        if self.window.is_some() || self.opening.is_some() {
            return;
        }
        let window = view::open(cx.entity(), self, cx);
        self.opening = Some(cx.spawn(async move |this, cx| {
            let window = window.await;
            let _ = this.update(cx, |battery, _| {
                battery.window = window.ok();
                battery.opening = None;
            });
        }));
    }

    /// 숨길 때는 창을 없애 그래픽 메모리를 돌려준다.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        match self.window.take() {
            Some(window) => {
                let _ = window.update(cx, |_, window, _| window.remove_window());
                self.saved.save();
            }
            None => self.show(cx),
        }
    }

    pub fn set_on_top(&mut self, on: bool, cx: &mut Context<Self>) {
        self.saved.on_top = on;
        self.saved.save();
        if let Some(window) = self.window {
            let _ = window.update(cx, |_, window, _| view::set_on_top(window, on));
        }
    }

    pub fn set_auto_switch(&mut self, on: bool) {
        self.saved.auto_switch = on;
        self.saved.save();
    }

    /// 빈 이름이면 소리 장치 이름으로 되돌린다.
    pub fn rename(&mut self, usb_id: &str, name: &str, cx: &mut Context<Self>) {
        let name: String = name.trim().chars().take(40).collect();
        let known = self.saved.dongles.entry(usb_id.to_owned()).or_default();
        known.name = (!name.is_empty()).then_some(name);
        self.saved.save();
        self.refresh(cx);
    }

    pub fn moved(&mut self, to: Point<Pixels>) {
        let to = Some((to.x.into(), to.y.into()));
        self.unsaved |= self.saved.position != to;
        self.saved.position = to;
    }
}

fn remember(known: &mut Known, levels: Levels) {
    let at = unix_now();
    for (i, percent) in levels.percent.into_iter().enumerate() {
        let Some(percent) = percent else { continue };
        let now = Reading { percent, at };
        let last = known.last[i].replace(now);
        // 케이스는 소모를 재지 않는다
        if let Some(drain) = known.drains.get_mut(i) {
            drain.add(last, now);
        }
    }
}

fn row(one: &Connected, known: &Known, name: String, playing: bool) -> Row {
    let seen = known.last.iter().flatten().map(|r| r.at).max();
    let status = match (one.checked, one.now, seen) {
        (false, _, _) => "확인 중".into(),
        (true, Some(_), _) if playing => "소리 출력 중".into(),
        (true, Some(_), _) => "연결됨".into(),
        (true, None, Some(at)) => format!("연결 안 됨, {} 값", clock(at)),
        (true, None, None) => "연결 안 됨".into(),
    };
    let now = one.now.unwrap_or_default();
    let away = [
        one.link.is_some_and(|l| !l.left),
        one.link.is_some_and(|l| !l.right),
        false,
    ];
    let [left, right, case] = [0, 1, 2].map(|i| {
        let (live, charging) = (now.percent[i].is_some(), now.charging[i]);
        let note = if charging {
            "충전 중".into()
        } else if i < 2 && away[i] {
            // 케이스에 넣은 것과 전원이 꺼진 것은 구분되지 않는다
            let last = known.last[i];
            match last.and_then(|last| known.drains[i].estimate(last, unix_now())) {
                Some(percent) => format!("충전했다면 약 {percent}%"),
                None => "꺼짐 또는 케이스 안".into(),
            }
        } else if i < 2 && live {
            let drain = &known.drains[i];
            match (drain.per_hour(), drain.charged) {
                (Some(rate), _) => format!("시간당 {rate:.1}%"),
                (None, Some(c)) => format!("{}분 동안 +{}% 충전", c.seconds / 60, c.gained),
                (None, None) => "소모 측정 중".into(),
            }
        } else {
            String::new()
        };
        Cell {
            part: ["왼쪽", "오른쪽", "케이스"][i],
            percent: now.percent[i].or(known.last[i].map(|r| r.percent)),
            live,
            charging,
            note,
        }
    });
    let color = known.color.and_then(color);
    Row {
        usb_id: one.dongle.usb_id.clone(),
        name,
        color,
        status,
        buds: [left, right],
        case,
    }
}

/// 소니 헤드폰이 공통으로 쓰는 색 번호. INZONE Hub도 12를 주황(Fnatic)으로 다룬다.
fn color(id: u8) -> Option<(&'static str, u32)> {
    match id {
        1 => Some(("블랙", 0x2B2B2E)),
        2 => Some(("화이트", 0xF4F4F2)),
        12 => Some(("오렌지", 0xFF6A13)),
        14 => Some(("퍼플", 0x8E6BD8)),
        _ => None,
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// 오늘이면 "20:05", 아니면 "12월 24일 20:05"
fn clock(at: i64) -> String {
    let (then, today) = (local(at), local(unix_now()));
    let time = format!("{:02}:{:02}", then.wHour, then.wMinute);
    if (then.wYear, then.wMonth, then.wDay) == (today.wYear, today.wMonth, today.wDay) {
        time
    } else {
        format!("{}월 {}일 {time}", then.wMonth, then.wDay)
    }
}

fn local(at: i64) -> SYSTEMTIME {
    // 1601년부터 100나노초 단위로 센 값
    let ticks = u64::try_from((at + 11_644_473_600).saturating_mul(10_000_000)).unwrap_or(0);
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: 모든 포인터는 이 함수의 지역 변수를 가리킨다.
    unsafe {
        let _ = FileTimeToSystemTime(&file, &mut utc);
        let _ = SystemTimeToTzSpecificLocalTime(None, &utc, &mut local);
    }
    local
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn one(link: (bool, bool), now: Option<Levels>) -> Connected {
        let dongle = Dongle {
            hid_path: String::new(),
            usb_id: "a".into(),
            sound_name: None,
            endpoint: None,
        };
        let link = Some(Link {
            left: link.0,
            right: link.1,
        });
        Connected {
            session: 1,
            dongle,
            link,
            now,
            checked: true,
        }
    }

    #[test]
    fn keeps_last_value_of_a_docked_bud() {
        let mut known = Known::default();
        remember(
            &mut known,
            Levels {
                percent: [Some(80), Some(70), Some(95)],
                ..Default::default()
            },
        );
        let now = Levels {
            percent: [Some(79), None, Some(95)],
            ..Default::default()
        };
        remember(&mut known, now);
        let row = row(
            &one((true, false), Some(now)),
            &known,
            "버즈 1".into(),
            true,
        );
        assert_eq!(row.status, "소리 출력 중");
        assert_eq!((row.buds[0].percent, row.buds[0].live), (Some(79), true));
        assert_eq!((row.buds[1].percent, row.buds[1].live), (Some(70), false));
        assert_eq!(row.buds[1].note, "꺼짐 또는 케이스 안");
    }

    #[test]
    fn shows_reported_charging() {
        let now = Levels {
            percent: [Some(50); 3],
            charging: [true, false, true],
        };
        let row = row(
            &one((true, true), Some(now)),
            &Known::default(),
            "버즈 1".into(),
            false,
        );
        assert!(row.case.charging);
        assert_eq!(row.buds.map(|c| c.note), ["충전 중", "소모 측정 중"]);
    }
}
