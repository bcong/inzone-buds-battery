//! 다른 프로그램을 쓰는 중에도 듣는 단축키. 처음에는 하나도 없고 사용자가 직접 정한다.

use crate::app::Message;
use async_channel::Sender;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui_kit::Keystroke;
use std::collections::BTreeMap;
use std::str::FromStr;

/// 단축키와 Stream Deck 단추로 할 수 있는 일
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Window,
    Output,
    Noise,
    Mic,
    VolumeUp,
    VolumeDown,
}

impl Action {
    pub const ALL: [Self; 6] = [
        Self::Window,
        Self::Output,
        Self::Noise,
        Self::Mic,
        Self::VolumeUp,
        Self::VolumeDown,
    ];

    /// 저장 파일과 Stream Deck 플러그인이 쓰는 이름
    pub fn key(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Output => "output",
            Self::Noise => "noise",
            Self::Mic => "mic",
            Self::VolumeUp => "volume-up",
            Self::VolumeDown => "volume-down",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Window => "창 보이기·숨기기",
            Self::Output => "소리 낼 버즈 바꾸기",
            Self::Noise => "소음 제어 전환",
            Self::Mic => "마이크 음소거",
            Self::VolumeUp => "버즈 음량 올리기",
            Self::VolumeDown => "버즈 음량 내리기",
        }
    }
}

/// 저장된 단축키. 모르는 이름과 읽을 수 없는 키는 건너뛴다.
fn read(saved: &BTreeMap<String, String>) -> impl Iterator<Item = (Action, HotKey)> {
    saved
        .iter()
        .filter_map(|(action, key)| Some((Action::from_key(action)?, HotKey::from_str(key).ok()?)))
}

pub struct Shortcuts {
    /// 만들지 못했으면 단축키 없이 돈다
    manager: Option<GlobalHotKeyManager>,
    on: Vec<(Action, HotKey)>,
    /// 다른 프로그램이 먼저 쓰고 있어 듣지 못하는 것
    pub taken: Vec<Action>,
}

impl Shortcuts {
    /// 창이 메시지를 받는 주 스레드에서만 만든다.
    pub fn new(messages: Sender<Message>) -> Self {
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed {
                let _ = messages.try_send(Message::Shortcut(event.id));
            }
        }));
        let manager = GlobalHotKeyManager::new();
        if let Err(error) = &manager {
            eprintln!("단축키를 쓸 수 없습니다: {error}");
        }
        Self {
            manager: manager.ok(),
            on: Vec::new(),
            taken: Vec::new(),
        }
    }

    pub fn start(&mut self, saved: &BTreeMap<String, String>) {
        self.stop();
        for (action, key) in read(saved) {
            if self.free(key) {
                self.on.push((action, key));
            } else {
                self.taken.push(action);
            }
        }
    }

    pub fn stop(&mut self) {
        self.taken.clear();
        for (_, key) in self.on.drain(..) {
            if let Some(manager) = &self.manager {
                let _ = manager.unregister(key);
            }
        }
    }

    /// 이 키를 듣기 시작한다. 다른 프로그램이 쓰고 있으면 거짓
    fn free(&self, key: HotKey) -> bool {
        let manager = self.manager.as_ref();
        manager.is_some_and(|m| m.register(key).is_ok())
    }

    /// 멈춘 동안 이 키를 쓸 수 있는지만 본다.
    pub fn can_use(&self, key: HotKey) -> bool {
        let free = self.free(key);
        if free && let Some(manager) = &self.manager {
            let _ = manager.unregister(key);
        }
        free
    }

    pub fn action(&self, id: u32) -> Option<Action> {
        let mut on = self.on.iter();
        on.find(|(_, key)| key.id() == id)
            .map(|(action, _)| *action)
    }
}

/// 누른 글자, Shift와 함께 누르면 나오는 글자, 자판의 자리
const MARKS: [(&str, &str, Code); 21] = [
    ("1", "!", Code::Digit1),
    ("2", "@", Code::Digit2),
    ("3", "#", Code::Digit3),
    ("4", "$", Code::Digit4),
    ("5", "%", Code::Digit5),
    ("6", "^", Code::Digit6),
    ("7", "&", Code::Digit7),
    ("8", "*", Code::Digit8),
    ("9", "(", Code::Digit9),
    ("0", ")", Code::Digit0),
    ("-", "_", Code::Minus),
    ("=", "+", Code::Equal),
    ("[", "{", Code::BracketLeft),
    ("]", "}", Code::BracketRight),
    ("\\", "|", Code::Backslash),
    (";", ":", Code::Semicolon),
    ("'", "\"", Code::Quote),
    (",", "<", Code::Comma),
    (".", ">", Code::Period),
    ("/", "?", Code::Slash),
    ("`", "~", Code::Backquote),
];

const NAMED: [(&str, &str, Code); 11] = [
    ("space", "Space", Code::Space),
    ("up", "↑", Code::ArrowUp),
    ("down", "↓", Code::ArrowDown),
    ("left", "←", Code::ArrowLeft),
    ("right", "→", Code::ArrowRight),
    ("home", "Home", Code::Home),
    ("end", "End", Code::End),
    ("pageup", "PgUp", Code::PageUp),
    ("pagedown", "PgDn", Code::PageDown),
    ("insert", "Ins", Code::Insert),
    ("delete", "Del", Code::Delete),
];

/// 누른 키를 단축키로 바꾼다. 쓸 수 없으면 이유를 준다.
pub fn from_keystroke(pressed: &Keystroke) -> Result<HotKey, &'static str> {
    let held = pressed.modifiers;
    let mut mods = Modifiers::empty();
    mods.set(Modifiers::CONTROL, held.control);
    mods.set(Modifiers::ALT, held.alt);
    mods.set(Modifiers::SHIFT, held.shift);
    mods.set(Modifiers::META, held.platform);
    let key = pressed.key.as_str();
    let function = key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok());
    let code = if let Some(number) = function.filter(|n| (1..=24).contains(n)) {
        Code::from_str(&format!("F{number}")).ok()
    } else if key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic() {
        Code::from_str(&format!("Key{}", key.to_ascii_uppercase())).ok()
    } else if let Some((_, shifted, code)) = MARKS.iter().find(|m| m.0 == key || m.1 == key) {
        // 화면 쪽은 "Shift와 1"을 "!"로 알려 준다
        mods |= if *shifted == key {
            Modifiers::SHIFT
        } else {
            Modifiers::empty()
        };
        Some(*code)
    } else {
        NAMED.iter().find(|n| n.0 == key).map(|n| n.2)
    };
    let code = code.ok_or("쓸 수 없는 키입니다")?;
    // 글자 키만 정하면 다른 프로그램에서 그 글자를 칠 수 없게 된다
    let safe = Modifiers::CONTROL | Modifiers::ALT | Modifiers::META;
    if function.is_none() && !mods.intersects(safe) {
        return Err("Ctrl, Alt, Win 중 하나와 함께 누르세요");
    }
    Ok(HotKey::new(Some(mods), code))
}

/// 화면에 보일 키 이름들
pub fn names(saved: &str) -> Vec<String> {
    let Ok(key) = HotKey::from_str(saved) else {
        return Vec::new();
    };
    let held = [
        (Modifiers::CONTROL, "Ctrl"),
        (Modifiers::ALT, "Alt"),
        (Modifiers::SHIFT, "Shift"),
        (Modifiers::META, "Win"),
    ];
    let mut names: Vec<String> = held
        .into_iter()
        .filter(|(held, _)| key.mods.contains(*held))
        .map(|(_, name)| name.to_owned())
        .collect();
    let mark = MARKS.iter().find(|m| m.2 == key.key).map(|m| m.0);
    let named = NAMED.iter().find(|n| n.2 == key.key).map(|n| n.1);
    let code = key.key.to_string();
    let plain = code.strip_prefix("Key").unwrap_or(&code);
    names.push(mark.or(named).unwrap_or(plain).to_owned());
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(text: &str) -> Keystroke {
        // 오류가 글자를 빌려 간다
        Keystroke::parse(text.to_owned().leak()).unwrap()
    }

    fn saved(pressed: &str) -> Result<Vec<String>, &'static str> {
        let pressed = press(pressed);
        let key = from_keystroke(&pressed)?;
        // 저장했다가 다시 읽어도 같은 키여야 한다
        assert_eq!(HotKey::from_str(&key.into_string()).unwrap(), key);
        Ok(names(&key.into_string()))
    }

    #[test]
    fn keys_survive_saving() {
        assert_eq!(saved("ctrl-alt-n").unwrap(), ["Ctrl", "Alt", "N"]);
        assert_eq!(saved("f13").unwrap(), ["F13"]);
        assert_eq!(saved("ctrl-!").unwrap(), ["Ctrl", "Shift", "1"]);
        for (key, ..) in NAMED {
            assert_eq!(saved(&format!("ctrl-{key}")).unwrap().len(), 2);
        }
        for (key, shifted, code) in MARKS {
            let press = |key: &str| Keystroke {
                key: key.into(),
                ..press("alt-a")
            };
            assert_eq!(from_keystroke(&press(key)).unwrap().key, code);
            let both = from_keystroke(&press(shifted)).unwrap();
            assert_eq!(both.mods, Modifiers::ALT | Modifiers::SHIFT);
            assert_eq!(HotKey::from_str(&both.into_string()).unwrap(), both);
        }
        for number in 1..=24 {
            assert_eq!(
                saved(&format!("f{number}")).unwrap(),
                [format!("F{number}")]
            );
        }
    }

    #[test]
    fn refuses_keys_needed_for_typing() {
        assert!(saved("n").is_err());
        assert!(saved("shift-n").is_err());
        assert!(saved("space").is_err());
        assert!(saved("ctrl-tab").is_err());
    }

    #[test]
    fn skips_what_it_does_not_know() {
        let saved = BTreeMap::from([
            ("mic".to_owned(), "control+KeyM".to_owned()),
            ("later".to_owned(), "control+KeyL".to_owned()),
            ("noise".to_owned(), "???".to_owned()),
        ]);
        let found: Vec<Action> = read(&saved).map(|(action, _)| action).collect();
        assert_eq!(found, [Action::Mic]);
        for action in Action::ALL {
            assert_eq!(Action::from_key(action.key()), Some(action));
        }
    }
}
