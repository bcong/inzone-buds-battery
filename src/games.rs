//! 게임이 켜져 있는지 보고, 고를 수 있게 지금 창을 띄운 프로그램을 알려 준다.
//! 실행 중인 프로그램의 파일 이름만 읽고 게임 자체는 건드리지 않는다.

use crate::app::Message;
use crate::settings::{NOISE, VOLUME, Values};
use async_channel::Sender;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId,
    IsWindowVisible, WS_EX_TOOLWINDOW,
};
use windows_core::{BOOL, Owned};

const EVERY: Duration = Duration::from_secs(3);
/// 창은 있지만 게임일 수 없는 Windows의 것
const NOT_GAMES: [&str; 6] = [
    "explorer.exe",
    "applicationframehost.exe",
    "textinputhost.exe",
    "systemsettings.exe",
    "shellexperiencehost.exe",
    "inzone-desk.exe",
];

/// 게임이 켜져 있는 동안의 설정. `None`이면 그대로 둔다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Game {
    pub name: String,
    pub noise: Option<u8>,
    pub volume: Option<u8>,
}

impl Game {
    /// 이 항목을 얼마로 할지
    fn wants(&self, id: u8) -> Option<u8> {
        match id {
            NOISE => self.noise,
            VOLUME => self.volume,
            _ => None,
        }
    }
}

/// 게임 때문에 바꾼 값과 그 전 값. 게임이 끝나면 돌려놓는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Borrowed {
    before: u8,
    set: u8,
}

/// 게임이 바꾸는 항목과, 그 값에서 바꿀 자리
const ITEMS: [(u8, usize); 2] = [(NOISE, 0), (VOLUME, 1)];

/// 지금 켜진 게임(없으면 `None`)에 맞춰 버즈에 써야 할 값. 그동안 사용자가 직접 바꾼 값은 건드리지 않는다.
pub fn follow(
    game: Option<&Game>,
    values: &Values,
    borrowed: &mut BTreeMap<u8, Borrowed>,
) -> Values {
    let mut changes = Values::new();
    for (id, at) in ITEMS {
        let Some(value) = values.get(&id) else {
            continue;
        };
        let Some(now) = value.get(at).copied() else {
            continue;
        };
        let old = borrowed.get(&id).copied();
        let to = match (game.and_then(|g| g.wants(id)), old) {
            (Some(set), None) => {
                borrowed.insert(id, Borrowed { before: now, set });
                set
            }
            (Some(set), Some(old)) if old.set != set => {
                borrowed.insert(id, Borrowed { set, ..old });
                set
            }
            (Some(_), Some(_)) | (None, None) => now,
            (None, Some(old)) => {
                borrowed.remove(&id);
                if now == old.set { old.before } else { now }
            }
        };
        if to != now {
            let mut value = value.clone();
            value[at] = to;
            changes.insert(id, value);
        }
    }
    changes
}

/// 지켜볼 프로그램의 파일 이름(소문자)
pub type Watched = Arc<Mutex<BTreeSet<String>>>;

/// 지켜보는 것 가운데 켜진 것이 바뀔 때마다 알린다. 지켜볼 것이 없으면 프로그램 목록을 읽지 않는다.
pub fn watch(watched: Watched, messages: Sender<Message>) {
    std::thread::spawn(move || {
        let mut before = None;
        loop {
            let wanted = watched
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let mut running = BTreeSet::new();
            if !wanted.is_empty() {
                let programs = programs();
                // 목록을 읽지 못했을 때 게임이 꺼진 것으로 보지 않는다
                if programs.is_empty() {
                    std::thread::sleep(EVERY);
                    continue;
                }
                running.extend(programs.into_values().filter(|name| wanted.contains(name)));
            }
            if before.as_ref() != Some(&running) {
                if messages
                    .send_blocking(Message::Playing(running.clone()))
                    .is_err()
                {
                    return;
                }
                before = Some(running);
            }
            std::thread::sleep(EVERY);
        }
    });
}

/// 실행 중인 프로그램의 번호와 파일 이름(소문자)
fn programs() -> BTreeMap<u32, String> {
    let mut found = BTreeMap::new();
    // SAFETY: 받은 핸들은 Owned가 한 번만 닫는다. 구조체는 크기를 적어 넘기고 호출 동안 살아 있다.
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let list = Owned::new(list);
        let mut one = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(*list, &mut one);
        while more.is_ok() {
            found.insert(one.th32ProcessID, text(&one.szExeFile).to_lowercase());
            more = Process32NextW(*list, &mut one);
        }
    }
    found
}

/// 끝의 0 앞까지
fn text(units: &[u16]) -> String {
    let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// 지금 창을 띄운 프로그램의 파일 이름과 창 제목
pub fn open_programs() -> Vec<(String, String)> {
    let mut windows: Vec<(u32, String)> = Vec::new();
    // SAFETY: 부르는 동안만 쓰이는 지역 변수의 주소를 넘기고, 콜백은 이 호출 안에서만 불린다.
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut windows as isize));
    }
    let names = programs();
    let mut seen = BTreeSet::new();
    let mut found: Vec<(String, String)> = windows
        .into_iter()
        .filter_map(|(id, title)| Some((names.get(&id)?.clone(), title)))
        .filter(|(exe, _)| !NOT_GAMES.contains(&exe.as_str()) && seen.insert(exe.clone()))
        .collect();
    found.sort_by_key(|(_, title)| title.to_lowercase());
    found
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `open_programs`가 넘긴 지역 변수의 주소이고 이 호출이 끝날 때까지 다른 곳에서 쓰지 않는다.
    let list = unsafe { &mut *(list.0 as *mut Vec<(u32, String)>) };
    let mut title = [0u16; 80];
    let (mut id, mut cloaked) = (0u32, 0u32);
    // SAFETY: 열거 중인 창의 정보를 지역 변수에 읽기만 하고, 크기는 모두 맞다.
    let shown = unsafe {
        GetWindowTextW(window, &mut title);
        GetWindowThreadProcessId(window, Some(&mut id));
        let _ = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast::<c_void>(),
            size_of::<u32>() as u32,
        );
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        IsWindowVisible(window).as_bool() && style & WS_EX_TOOLWINDOW.0 == 0
    };
    let title = text(&title);
    if shown && cloaked == 0 && !title.trim().is_empty() {
        list.push((id, title.trim().to_owned()));
    }
    true.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(noise: Option<u8>, volume: Option<u8>) -> Game {
        Game {
            name: String::new(),
            noise,
            volume,
        }
    }

    #[test]
    fn puts_everything_back_after_the_game() {
        let mut values = Values::from([(NOISE, vec![2, 20, 255, 1]), (VOLUME, vec![0, 14, 255])]);
        let before = values.clone();
        let mut borrowed = BTreeMap::new();
        let first = game(Some(1), Some(20));
        let changes = follow(Some(&first), &values, &mut borrowed);
        assert_eq!(changes[&NOISE], [1, 20, 255, 1]);
        assert_eq!(changes[&VOLUME], [0, 20, 255]);
        values.extend(changes);
        // 게임하는 동안은 다시 바꾸지 않는다
        assert!(follow(Some(&first), &values, &mut borrowed).is_empty());
        // 다른 게임으로 바로 넘어가도 처음 값을 기억한다
        values.extend(follow(Some(&game(Some(0), None)), &values, &mut borrowed));
        assert_eq!((values[&NOISE][0], values[&VOLUME][1]), (0, 14));
        values.extend(follow(None, &values, &mut borrowed));
        assert_eq!(values, before);
        assert!(borrowed.is_empty());
    }

    #[test]
    fn leaves_what_the_user_changed_during_the_game() {
        let mut values = Values::from([(VOLUME, vec![0, 14, 255])]);
        let mut borrowed = BTreeMap::new();
        let game = game(Some(1), Some(20));
        values.extend(follow(Some(&game), &values, &mut borrowed));
        values.insert(VOLUME, vec![0, 25, 255]);
        assert!(follow(Some(&game), &values, &mut borrowed).is_empty());
        assert!(follow(None, &values, &mut borrowed).is_empty());
        // 읽지 못한 항목은 빌리지도 않는다
        assert!(borrowed.is_empty());
    }

    #[test]
    fn finds_this_process() {
        let me = std::env::current_exe().unwrap();
        let me = me.file_name().unwrap().to_string_lossy().to_lowercase();
        assert_eq!(programs().get(&std::process::id()), Some(&me));
    }
}
