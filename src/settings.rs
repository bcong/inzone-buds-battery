//! 이어폰에 저장되는 설정. 값은 이어폰이 쓰는 바이트 그대로 두고, 여기서만 뜻을 풀거나 맞출 값을 만든다.

use std::collections::BTreeMap;

/// 항목 번호별 값
pub type Values = BTreeMap<u8, Vec<u8>>;

/// Windows의 출력 음량(퍼센트). 이어폰이 쓰지 않는 번호라 함께 담는다.
pub const WINDOWS_VOLUME: u8 = 0x00;
pub const VOLUME: u8 = 0x21;
const BALANCE: u8 = 0x22;
const SIDETONE: u8 = 0x23;
pub const MIC: u8 = 0x24;
pub const NOISE: u8 = 0x41;
const NOISE_CYCLE: u8 = 0x42;
const NOISE_START: u8 = 0x43;
const POWER_OFF: u8 = 0x81;
const LANGUAGE: u8 = 0x83;
const GUIDANCE: u8 = 0x84;
pub const DESTINATION: u8 = 0x85;
pub const TOUCH: u8 = 0x8D;
pub const CALL_SWITCH: u8 = 0x8E;

/// 맞추는 항목. 마이크 음소거는 그때그때 바꾸는 상태라 뺀다.
const SYNCED: [u8; 12] = [
    WINDOWS_VOLUME,
    VOLUME,
    BALANCE,
    SIDETONE,
    NOISE,
    NOISE_CYCLE,
    NOISE_START,
    POWER_OFF,
    LANGUAGE,
    GUIDANCE,
    TOUCH,
    CALL_SWITCH,
];

/// 화면에 보일 이름과 값, 고치는 방법. 한 항목이 여러 줄로 나뉘기도 한다.
pub struct Line {
    pub label: &'static str,
    pub id: u8,
    /// 값에서 이 줄이 보여 주고 고치는 자리
    at: usize,
    pub control: Control,
    show: fn(&[u8]) -> String,
}

pub enum Control {
    /// 가장 작은 값, 가장 큰 값, 한 칸
    Slider(u8, u8, u8),
    /// 켰을 때의 값
    Switch(u8),
    Choice(&'static [(&'static str, u8)]),
    /// `at`부터 차례로 켜고 끄는 칸
    Several(&'static [&'static str]),
    /// 두드리는 방법마다 기능을 고른다
    Touch,
}
use Control::{Choice, Several, Slider, Switch, Touch};

/// 맞추기 전에 보여 줄 줄 전부. `SYNCED`의 모든 항목이 들어 있다.
pub const LINES: [Line; 15] = [
    line("버즈 음량", VOLUME, 1, Slider(0, 30, 1), |v| {
        format!("{} / 30", v[1])
    }),
    line(
        "Windows 음량",
        WINDOWS_VOLUME,
        0,
        Slider(0, 100, 1),
        |v| format!("{}%", v[0]),
    ),
    line(
        "게임·채팅 균형",
        BALANCE,
        0,
        Slider(0, 100, 10),
        |v| balance(v[0]),
    ),
    line(
        "내 목소리 듣기",
        SIDETONE,
        0,
        Slider(0, 10, 1),
        |v| match v[0] {
            0 => "끔".into(),
            level => format!("{level} / 10"),
        },
    ),
    line(
        "소음 제어",
        NOISE,
        0,
        Choice(&[("끔", 0), ("노이즈 캔슬링", 1), ("주변 소리", 2)]),
        |v| noise(v[0]).into(),
    ),
    line("주변 소리 크기", NOISE, 1, Slider(1, 20, 1), |v| {
        format!("{} / 20", v[1])
    }),
    line("음성 집중", NOISE, 3, Switch(1), |v| on_off(v[3])),
    line(
        "소음 제어 전환",
        NOISE_CYCLE,
        0,
        Several(&["끔", "소음", "주변"]),
        |v| {
            let used = (0..3).filter(|i| v[*i] == 1);
            let names: Vec<&str> = used.map(|i| ["끔", "소음", "주변"][i]).collect();
            names.join(", ")
        },
    ),
    line(
        "켤 때 소음 제어",
        NOISE_START,
        0,
        Choice(&[("끔", 0), ("소음", 1), ("주변", 2), ("끌 때 상태", 3)]),
        |v| match v[0] {
            3 => "끌 때 상태".into(),
            mode => noise(mode).into(),
        },
    ),
    line("자동 전원 끄기", POWER_OFF, 0, Switch(15), |v| match v[0] {
        0 => "끔".into(),
        minutes => format!("{minutes}분"),
    }),
    line("음성 안내", GUIDANCE, 0, Switch(1), |v| on_off(v[0])),
    line(
        "안내 언어",
        LANGUAGE,
        0,
        Choice(&[("영어", 0), ("일본어", 1), ("중국어", 2)]),
        |v| ["영어", "일본어", "중국어"][usize::from(v[0])].into(),
    ),
    line("전화 자동 전환", CALL_SWITCH, 0, Switch(1), |v| {
        on_off(v[0])
    }),
    line("왼쪽 터치", TOUCH, 0, Touch, |v| touch(v, 0)),
    line("오른쪽 터치", TOUCH, 0, Touch, |v| touch(v, 1)),
];

/// 맞추지는 않지만 고칠 수 있는 줄
pub const MIC_LINE: Line = line("마이크 음소거", MIC, 0, Switch(1), |v| on_off(v[0]));

const fn line(
    label: &'static str,
    id: u8,
    at: usize,
    control: Control,
    show: fn(&[u8]) -> String,
) -> Line {
    Line {
        label,
        id,
        at,
        control,
        show,
    }
}

impl Line {
    /// 아직 읽지 못했거나 모르는 값이면 `None`
    pub fn text(&self, values: &Values) -> Option<String> {
        let value = values.get(&self.id).filter(|v| known(self.id, v))?;
        Some((self.show)(value))
    }

    /// 이 줄의 `offset`번째 칸 값
    pub fn part(&self, values: &Values, offset: usize) -> Option<u8> {
        let value = values.get(&self.id).filter(|v| known(self.id, v))?;
        value.get(self.at + offset).copied()
    }

    /// 한 칸만 바꾼 값. 아직 읽지 못했거나 바꿀 수 없는 값이면 `None`.
    pub fn edited(&self, values: &Values, offset: usize, to: u8) -> Option<Vec<u8>> {
        let mut value = values.get(&self.id)?.clone();
        *value.get_mut(self.at + offset)? = to;
        // 버즈에서 전환할 모드는 둘 이상이어야 한다
        let enough = self.id != NOISE_CYCLE || value.iter().filter(|m| **m == 1).count() >= 2;
        (enough && known(self.id, &value)).then_some(value)
    }
}

/// 버즈를 두드리는 방법
pub const TAPS: [(&str, u8); 4] = [("한 번", 0), ("두 번", 1), ("세 번", 2), ("길게", 7)];

/// 터치에 넣을 수 있는 기능. 이어폰이 알려 준 목록이고, 퀵 어텐션은 길게 누를 때만 된다.
pub fn touch_choices(tap: u8) -> impl Iterator<Item = (u8, String)> {
    [0, 1, 16, 32, 33, 34, 35, 36, 112, 113, 114]
        .into_iter()
        .filter(move |f| *f != 16 || tap == 7)
        .map(|f| (f, function_name(f)))
}

pub fn touch_function(values: &Values, side: u8, tap: u8) -> Option<u8> {
    let param = values.get(&TOUCH).filter(|v| known(TOUCH, v))?;
    let actions = touch_actions(param, side);
    Some(actions.iter().find(|a| a.0 == tap).map_or(0, |a| a.1))
}

/// 동작 하나를 바꾼 터치 설정. INZONE Hub의 "사용자 지정" 프리셋으로 쓴다.
pub fn edited_touch(values: &Values, side: u8, tap: u8, function: u8) -> Option<Vec<u8>> {
    let mut param = vec![2];
    for key in [0, 1] {
        let preset = 113 + key;
        param.extend([key, 0, preset, 1, preset, 0, TAPS.len() as u8]);
        for (_, action) in TAPS {
            let chosen = if (key, action) == (side, tap) {
                function
            } else {
                touch_function(values, key, action)?
            };
            param.extend([action, chosen, 1, chosen]);
        }
    }
    known(TOUCH, &param).then_some(param)
}

/// 버즈를 눌러 바꿀 때와 같은 차례로 다음 소음 제어. 아직 읽지 못했으면 `None`.
pub fn next_noise(values: &Values) -> Option<Vec<u8>> {
    let mut value = values.get(&NOISE).filter(|v| known(NOISE, v))?.clone();
    let cycle = values.get(&NOISE_CYCLE).filter(|v| known(NOISE_CYCLE, v));
    let used = |mode: &u8| cycle.is_none_or(|c| c[usize::from(*mode)] == 1);
    value[0] = (1..=3).map(|step| (value[0] + step) % 3).find(used)?;
    Some(value)
}

pub fn flipped_mic(values: &Values) -> Option<Vec<u8>> {
    let now = MIC_LINE.part(values, 0)?;
    MIC_LINE.edited(values, 0, 1 - now)
}

/// 버즈 음량을 올리거나 내린다. 끝에 닿으면 거기서 멈춘다.
pub fn louder(values: &Values, by: i8) -> Option<Vec<u8>> {
    let mut value = values.get(&VOLUME).filter(|v| known(VOLUME, v))?.clone();
    value[1] = value[1].saturating_add_signed(by).min(30);
    Some(value)
}

/// "소음 제어: 주변 소리"처럼 바꾼 항목 하나를 알리는 말
pub fn told(id: u8, value: &[u8]) -> Option<String> {
    let line = LINES.iter().chain([&MIC_LINE]).find(|l| l.id == id)?;
    let text = line.text(&Values::from([(id, value.to_vec())]))?;
    Some(format!("{}: {text}", line.label))
}

pub fn volume_muted(values: &Values) -> bool {
    values.get(&VOLUME).is_some_and(|v| v.first() == Some(&1))
}

/// 받은 패킷에서 이 프로그램이 아는 항목만 꺼낸다. 이 모델에 없는 항목(모두 0xFF)과 모르는 값은 버린다.
pub fn read(event: u8, param: &[u8]) -> Values {
    let mut values = Values::new();
    let mut rest = param;
    let mut add = |id: u8, size: usize| {
        let Some((value, tail)) = rest.split_at_checked(size) else {
            return;
        };
        rest = tail;
        let value = if id == TOUCH {
            plain_touch(value).unwrap_or_default()
        } else {
            value.to_vec()
        };
        if known(id, &value) {
            values.insert(id, value);
        }
    };
    match (event, param.len()) {
        // 앞의 7바이트는 모델과 배터리
        (0x06, 13) => {
            add(0xFF, 7);
            add(VOLUME, 3);
            add(BALANCE, 1);
            add(SIDETONE, 2);
        }
        (0x07, 10) => {
            add(MIC, 3);
            add(NOISE, 4);
            add(NOISE_CYCLE, 3);
        }
        // 1~4번은 이 모델에 없는 블루투스 설정, 6번은 LED, 끝은 출처마다 해석이 달라 따로 묻는다
        (0x08, 10) => {
            add(NOISE_START, 1);
            add(0xFF, 4);
            add(POWER_OFF, 1);
            add(0xFF, 1);
            add(LANGUAGE, 1);
            add(GUIDANCE, 1);
        }
        (WINDOWS_VOLUME, _) => {}
        (id, size) => add(id, size),
    }
    values
}

/// 뜻을 아는 값인지. 화면과 쓰기 모두 이 검사를 통과한 값만 다룬다.
fn known(id: u8, value: &[u8]) -> bool {
    match (id, value) {
        (WINDOWS_VOLUME | BALANCE, [v]) => *v <= 100,
        (VOLUME, [mute, level, _]) => *mute <= 1 && *level <= 30,
        (SIDETONE, [level, _]) => *level <= 10,
        (MIC, [mute, _, _]) => *mute <= 1,
        (NOISE, [mode, level, _, focus]) => *mode <= 2 && (1..=20).contains(level) && *focus <= 1,
        (NOISE_CYCLE, modes) => modes.len() == 3 && modes.iter().all(|m| *m <= 1),
        (NOISE_START, [mode]) => *mode <= 3,
        (POWER_OFF, [minutes]) => matches!(minutes, 0 | 15),
        (LANGUAGE, [language]) => *language <= 2,
        (GUIDANCE | DESTINATION | CALL_SWITCH, [on]) => *on <= 1,
        (TOUCH, keys) => {
            let known = |side| {
                let actions = touch_actions(keys, side);
                let choices = |tap| touch_choices(tap).map(|c| c.0);
                actions.iter().all(|a| choices(a.0).any(|f| f == a.1))
            };
            keys.len() <= 50 && plain_touch(keys).as_deref() == Some(keys) && known(0) && known(1)
        }
        _ => false,
    }
}

pub fn writable(id: u8, value: &[u8]) -> bool {
    id != WINDOWS_VOLUME && (id == MIC || SYNCED.contains(&id)) && known(id, value)
}

/// 기다리는 값 가운데 지금과 달라서 써야 할 값. 음량은 음소거를 지금 상태로 둔다.
pub fn remaining(pending: &Values, current: &Values) -> Values {
    let mut left = Values::new();
    for (id, value) in pending.iter().filter(|(id, v)| writable(**id, v)) {
        let now = current.get(id);
        let mut value = value.clone();
        if *id == VOLUME {
            value[0] = now.and_then(|v| v.first().copied()).unwrap_or(0);
        }
        if now != Some(&value) {
            left.insert(*id, value);
        }
    }
    left
}

/// `source`와 같아지도록 `target`에 써야 할 값. 음소거는 지금 상태를 지킨다.
pub fn difference(source: &Values, target: &Values) -> Values {
    SYNCED
        .into_iter()
        .filter_map(|id| {
            let mut wanted = source.get(&id).filter(|v| known(id, v))?.clone();
            let current = target.get(&id);
            if id == VOLUME {
                wanted[0] = current.and_then(|v| v.first().copied()).unwrap_or(0);
            }
            (current != Some(&wanted)).then_some((id, wanted))
        })
        .collect()
}

fn on_off(value: u8) -> String {
    if value == 0 { "끔" } else { "켬" }.into()
}

fn noise(mode: u8) -> &'static str {
    ["끔", "노이즈 캔슬링", "주변 소리"][usize::from(mode)]
}

/// 0은 게임만, 100은 채팅만 들린다. INZONE Hub처럼 5단계로 적는다.
fn balance(value: u8) -> String {
    let step = |distance: u8| f32::from(distance) / 10.;
    match value {
        0..50 => format!("게임 +{}", step(50 - value)),
        50 => "가운데".into(),
        _ => format!("채팅 +{}", step(value - 50)),
    }
}

/// 터치 설정에서 고른 것만 남긴다. INZONE Hub가 쓸 때와 같은 모양이다.
///
/// `[키 수, (키, 종류, 고른 프리셋, 1, 프리셋, 고정 동작 수, 사용자 동작 수, 동작...)...]`
/// 사용자 동작 `[동작, 기본 기능, 1, 고른 기능]`에서 기본 기능 자리는 기기마다 달라 고른 기능으로 채운다.
fn plain_touch(param: &[u8]) -> Option<Vec<u8>> {
    let mut plain = param.to_vec();
    let mut at = 1;
    for _ in 0..*param.first()? {
        let [_, _, _, 1, preset, fixed, custom] = *param.get(at..at + 7)? else {
            return None;
        };
        plain[at + 2] = preset;
        at += 7 + 2 * usize::from(fixed);
        for _ in 0..custom {
            let [_, _, 1, function] = *param.get(at..at + 4)? else {
                return None;
            };
            plain[at + 1] = function;
            at += 4;
        }
    }
    (at == param.len()).then_some(plain)
}

/// 한쪽 키의 (동작, 기능)들
fn touch_actions(param: &[u8], side: u8) -> Vec<(u8, u8)> {
    let mut at = 1;
    while let Some([key, _, _, _, _, fixed, custom]) = param.get(at..at + 7) {
        at += 7;
        let mut actions = Vec::new();
        for _ in 0..*fixed {
            actions.extend(param.get(at..at + 2).map(|a| (a[0], a[1])));
            at += 2;
        }
        for _ in 0..*custom {
            actions.extend(param.get(at..at + 4).map(|a| (a[0], a[3])));
            at += 4;
        }
        if *key == side {
            return actions;
        }
    }
    Vec::new()
}

/// 한쪽 키의 동작을 줄마다 하나씩. 아무것도 없으면 "없음".
fn touch(param: &[u8], side: u8) -> String {
    let actions = touch_actions(param, side);
    let used = TAPS.iter().filter_map(|(name, tap)| {
        let function = actions.iter().find(|a| a.0 == *tap && a.1 != 0)?.1;
        Some(format!("{name}: {}", function_name(function)))
    });
    let lines: Vec<String> = used.collect();
    if lines.is_empty() {
        "없음".into()
    } else {
        lines.join("\n")
    }
}

fn function_name(function: u8) -> String {
    match function {
        0 => "없음",
        1 => "소음 제어 전환",
        16 => "퀵 어텐션",
        32 => "재생·정지",
        33 => "다음 곡",
        34 => "이전 곡",
        35 => "음량 크게",
        36 => "음량 작게",
        112 => "마이크 음소거",
        113 => "게임 소리 크게",
        114 => "채팅 소리 크게",
        other => return format!("기능 {other}"),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("16진수"))
            .collect()
    }

    /// 실제 이어폰이 보낸 값
    fn real() -> Values {
        let mut values = Values::from([(WINDOWS_VOLUME, vec![100])]);
        for (event, param) in [
            (0x06, "0400600060FF5F0012FF3200FF"),
            (0x07, "00FFFF0114FF00000101"),
            (0x08, "03FFFFFFFF0FFF000100"),
            (
                0x8D,
                "0200000001710004002301000124010002010100077001010100100172000400230100012401000201010007700101",
            ),
            (0x8E, "00"),
        ] {
            values.extend(read(event, &bytes(param)));
        }
        values
    }

    #[test]
    fn explains_real_settings() {
        let values = real();
        let text: Vec<String> = LINES
            .iter()
            .map(|l| l.text(&values).expect(l.label))
            .collect();
        assert_eq!(
            text,
            [
                "18 / 30",
                "100%",
                "가운데",
                "끔",
                "노이즈 캔슬링",
                "20 / 20",
                "끔",
                "소음, 주변",
                "끌 때 상태",
                "15분",
                "켬",
                "영어",
                "끔",
                "길게: 소음 제어 전환",
                "길게: 소음 제어 전환",
            ]
        );
    }

    #[test]
    fn every_synced_item_is_shown() {
        for id in SYNCED {
            assert!(LINES.iter().any(|l| l.id == id), "{id:#x}");
        }
        assert!(LINES.iter().all(|l| SYNCED.contains(&l.id)));
    }

    #[test]
    fn sends_touch_settings_like_the_official_app() {
        // 이 값을 보내 실제 이어폰이 그대로 받아들인 것을 확인했다
        let plain = bytes(
            "0200007101710004000001000100010002000100070101010100720172000400000100010001000200010007010101",
        );
        assert_eq!(real()[&TOUCH], plain);
        assert!(writable(TOUCH, &plain));
        assert!(!writable(TOUCH, &plain[..plain.len() - 1]));
        assert_eq!(read(TOUCH, &[]), Values::new());
        assert_eq!(read(TOUCH, &[9, 9, 9]), Values::new());
    }

    #[test]
    fn copies_only_differences_and_keeps_mute() {
        let source = real();
        assert_eq!(difference(&source, &source), Values::new());
        let mut target = source.clone();
        target.insert(VOLUME, vec![1, 20, 0xFF]);
        target.insert(GUIDANCE, vec![0]);
        target.insert(MIC, vec![1, 0xFF, 0xFF]);
        assert_eq!(
            difference(&source, &target),
            Values::from([(VOLUME, vec![1, 18, 0xFF]), (GUIDANCE, vec![1])])
        );
        // 음소거만 다르면 바꿀 것이 없다
        target = source.clone();
        target.insert(VOLUME, vec![1, 18, 0xFF]);
        assert_eq!(difference(&source, &target), Values::new());
        // 읽지 못한 기기에는 전부, 읽지 못한 항목은 건너뛴다
        assert_eq!(difference(&source, &Values::new()).len(), SYNCED.len());
        assert_eq!(difference(&Values::new(), &source), Values::new());
    }

    #[test]
    fn skips_missing_and_damaged_values() {
        assert_eq!(read(0x06, &[4, 0]), Values::new());
        assert_eq!(read(0x82, &[0xFF]), Values::new());
        assert_eq!(read(LANGUAGE, &[9]), Values::new());
        assert_eq!(read(NOISE, &[7, 20, 0xFF, 0]), Values::new());
        assert_eq!(read(WINDOWS_VOLUME, &[50]), Values::new());
    }

    #[test]
    fn edits_one_part_of_a_setting() {
        let mut values = real();
        let line = |label| LINES.iter().find(|l| l.label == label).expect("줄");
        let level = line("주변 소리 크기");
        assert_eq!(level.edited(&values, 0, 7), Some(vec![1, 7, 0xFF, 0]));
        assert_eq!(level.edited(&values, 0, 21), None);
        assert_eq!(level.edited(&Values::new(), 0, 7), None);
        // 전환할 모드가 하나만 남게는 못 한다
        let cycle = line("소음 제어 전환");
        assert_eq!(cycle.edited(&values, 1, 0), None);
        assert_eq!(cycle.edited(&values, 0, 1), Some(vec![1, 1, 1]));

        let touch = edited_touch(&values, 1, 0, 32).expect("터치");
        assert!(writable(TOUCH, &touch));
        assert_eq!(touch.len(), real()[&TOUCH].len());
        values.insert(TOUCH, touch);
        assert_eq!(
            line("왼쪽 터치").text(&values),
            Some("길게: 소음 제어 전환".into())
        );
        assert_eq!(
            line("오른쪽 터치").text(&values),
            Some("한 번: 재생·정지\n길게: 소음 제어 전환".into())
        );
        // 퀵 어텐션은 길게 누를 때만
        assert_eq!(edited_touch(&values, 0, 0, 16), None);
        assert!(edited_touch(&values, 0, 7, 16).is_some());
        assert_eq!(edited_touch(&values, 0, 0, 99), None);
    }

    #[test]
    fn writes_only_what_is_left() {
        let current = real();
        let pending = Values::from([
            (GUIDANCE, vec![1]),
            (VOLUME, vec![1, 18, 0xFF]),
            (MIC, vec![1, 0xFF, 0xFF]),
            (LANGUAGE, vec![9]),
        ]);
        assert_eq!(
            remaining(&pending, &current),
            Values::from([(MIC, vec![1, 0xFF, 0xFF])])
        );
    }

    #[test]
    fn one_press_moves_one_step() {
        let mut values = Values::from([
            (NOISE, vec![0, 20, 255, 0]),
            (NOISE_CYCLE, vec![0, 1, 1]),
            (MIC, vec![0, 255, 255]),
            (VOLUME, vec![0, 29, 255]),
        ]);
        // 돌아가며 쓰지 않는 "끔"은 건너뛴다
        for mode in [1, 2, 1] {
            values.insert(NOISE, next_noise(&values).unwrap());
            assert_eq!(values[&NOISE], [mode, 20, 255, 0]);
        }
        assert_eq!(flipped_mic(&values).unwrap(), [1, 255, 255]);
        assert_eq!(louder(&values, 2).unwrap(), [0, 30, 255]);
        values.insert(VOLUME, vec![0, 1, 255]);
        assert_eq!(louder(&values, -2).unwrap(), [0, 0, 255]);
        let nothing = Values::new();
        assert!(next_noise(&nothing).is_none() && flipped_mic(&nothing).is_none());
        assert!(louder(&nothing, 2).is_none());
    }
}
