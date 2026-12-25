//! 항목마다 붙는 아이콘. Lucide(ISC 라이선스)에서 쓰는 것만 exe에 넣는다.

use gpui_kit::*;
use std::borrow::Cow;

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let found = ICONS.iter().find(|(name, _)| *name == path);
        Ok(found.map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

pub fn icon(name: &'static str, side: f32, color: u32) -> Svg {
    svg()
        .path(name)
        .flex_none()
        .size(px(side))
        .text_color(rgb(color))
}

/// 설정과 정보의 이름에 맞는 아이콘
pub fn of(label: &str) -> &'static str {
    match label {
        "이름" => "pencil",
        "기본 이름" => "headphones",
        "색" | "이어폰이 알려 준 색" => "palette",
        "버즈 음량" => "volume-2",
        "Windows 음량" | "Windows 소리 장치" => "monitor",
        "마이크 음소거" => "mic-off",
        "게임·채팅 균형" => "gamepad-2",
        "내 목소리 듣기" => "ear",
        "소음 제어" => "audio-lines",
        "주변 소리 크기" => "audio-waveform",
        "음성 집중" => "user-round-check",
        "소음 제어 전환" => "repeat",
        "켤 때 소음 제어" => "power",
        "자동 전원 끄기" => "timer",
        "음성 안내" => "message-circle",
        "안내 언어" => "languages",
        "전화 자동 전환" => "phone",
        "왼쪽 터치" | "오른쪽 터치" | "연결된 이어폰" => "headphones",
        "왼쪽 배터리" | "오른쪽 배터리" | "케이스" | "케이스 배터리" => {
            "battery"
        }
        "연결 방식" => "usb",
        "마지막 확인" => "clock",
        "펌웨어" => "cpu",
        "일련번호" => "hash",
        _ => "info",
    }
}

/// 버즈의 상태
pub fn of_status(status: &str) -> &'static str {
    match status {
        "소리 출력 중" => "volume-2",
        "연결됨" => "link-2",
        "연결 안 됨" => "link-2-off",
        "연결되면 설정 바뀜" => "hourglass",
        "설정 일부를 바꾸지 못함" => "triangle-alert",
        _ => "loader",
    }
}

/// 고르는 단추. 그림으로 알아보기 어려운 것은 `None`이고 글자로 쓴다.
pub fn of_choice(name: &str) -> Option<&'static str> {
    Some(match name {
        "끔" | "없음" => "ban",
        "노이즈 캔슬링" | "소음" => "audio-lines",
        "주변 소리" | "주변" => "wind",
        "끌 때 상태" => "rotate-ccw",
        "소음 제어 전환" => "repeat",
        "퀵 어텐션" => "hand",
        "재생·정지" => "play",
        "다음 곡" => "skip-forward",
        "이전 곡" => "skip-back",
        "음량 크게" => "volume-2",
        "음량 작게" => "volume-1",
        "마이크 음소거" => "mic-off",
        "게임 소리 크게" => "gamepad-2",
        "채팅 소리 크게" => "message-circle",
        _ => return None,
    })
}

const ICONS: [(&str, &[u8]); 59] = [
    (
        "arrow-left-right",
        include_bytes!("../../assets/icons/arrow-left-right.svg"),
    ),
    (
        "audio-lines",
        include_bytes!("../../assets/icons/audio-lines.svg"),
    ),
    (
        "audio-waveform",
        include_bytes!("../../assets/icons/audio-waveform.svg"),
    ),
    ("ban", include_bytes!("../../assets/icons/ban.svg")),
    (
        "battery-charging",
        include_bytes!("../../assets/icons/battery-charging.svg"),
    ),
    ("battery", include_bytes!("../../assets/icons/battery.svg")),
    ("bell", include_bytes!("../../assets/icons/bell.svg")),
    ("case", include_bytes!("../../assets/icons/case.svg")),
    ("check", include_bytes!("../../assets/icons/check.svg")),
    ("clock", include_bytes!("../../assets/icons/clock.svg")),
    ("cpu", include_bytes!("../../assets/icons/cpu.svg")),
    (
        "download",
        include_bytes!("../../assets/icons/download.svg"),
    ),
    ("ear", include_bytes!("../../assets/icons/ear.svg")),
    ("eye-off", include_bytes!("../../assets/icons/eye-off.svg")),
    (
        "gamepad-2",
        include_bytes!("../../assets/icons/gamepad-2.svg"),
    ),
    ("hand", include_bytes!("../../assets/icons/hand.svg")),
    ("hash", include_bytes!("../../assets/icons/hash.svg")),
    (
        "headphones",
        include_bytes!("../../assets/icons/headphones.svg"),
    ),
    (
        "hourglass",
        include_bytes!("../../assets/icons/hourglass.svg"),
    ),
    ("info", include_bytes!("../../assets/icons/info.svg")),
    (
        "languages",
        include_bytes!("../../assets/icons/languages.svg"),
    ),
    (
        "link-2-off",
        include_bytes!("../../assets/icons/link-2-off.svg"),
    ),
    ("link-2", include_bytes!("../../assets/icons/link-2.svg")),
    ("loader", include_bytes!("../../assets/icons/loader.svg")),
    ("log-out", include_bytes!("../../assets/icons/log-out.svg")),
    (
        "message-circle",
        include_bytes!("../../assets/icons/message-circle.svg"),
    ),
    ("mic-off", include_bytes!("../../assets/icons/mic-off.svg")),
    ("minus", include_bytes!("../../assets/icons/minus.svg")),
    ("monitor", include_bytes!("../../assets/icons/monitor.svg")),
    ("palette", include_bytes!("../../assets/icons/palette.svg")),
    ("pencil", include_bytes!("../../assets/icons/pencil.svg")),
    ("phone", include_bytes!("../../assets/icons/phone.svg")),
    ("pin", include_bytes!("../../assets/icons/pin.svg")),
    ("play", include_bytes!("../../assets/icons/play.svg")),
    (
        "power-off",
        include_bytes!("../../assets/icons/power-off.svg"),
    ),
    ("power", include_bytes!("../../assets/icons/power.svg")),
    (
        "keyboard",
        include_bytes!("../../assets/icons/keyboard.svg"),
    ),
    (
        "layout-grid",
        include_bytes!("../../assets/icons/layout-grid.svg"),
    ),
    ("copy", include_bytes!("../../assets/icons/copy.svg")),
    ("repeat", include_bytes!("../../assets/icons/repeat.svg")),
    ("rocket", include_bytes!("../../assets/icons/rocket.svg")),
    (
        "rotate-ccw",
        include_bytes!("../../assets/icons/rotate-ccw.svg"),
    ),
    (
        "settings-2",
        include_bytes!("../../assets/icons/settings-2.svg"),
    ),
    (
        "skip-back",
        include_bytes!("../../assets/icons/skip-back.svg"),
    ),
    (
        "skip-forward",
        include_bytes!("../../assets/icons/skip-forward.svg"),
    ),
    ("timer", include_bytes!("../../assets/icons/timer.svg")),
    (
        "triangle-alert",
        include_bytes!("../../assets/icons/triangle-alert.svg"),
    ),
    ("usb", include_bytes!("../../assets/icons/usb.svg")),
    (
        "user-round-check",
        include_bytes!("../../assets/icons/user-round-check.svg"),
    ),
    (
        "volume-1",
        include_bytes!("../../assets/icons/volume-1.svg"),
    ),
    (
        "volume-2",
        include_bytes!("../../assets/icons/volume-2.svg"),
    ),
    ("wind", include_bytes!("../../assets/icons/wind.svg")),
    (
        "battery-low",
        include_bytes!("../../assets/icons/battery-low.svg"),
    ),
    (
        "chart-column",
        include_bytes!("../../assets/icons/chart-column.svg"),
    ),
    (
        "maximize-2",
        include_bytes!("../../assets/icons/maximize-2.svg"),
    ),
    (
        "picture-in-picture-2",
        include_bytes!("../../assets/icons/picture-in-picture-2.svg"),
    ),
    ("plus", include_bytes!("../../assets/icons/plus.svg")),
    (
        "sparkles",
        include_bytes!("../../assets/icons/sparkles.svg"),
    ),
    ("x", include_bytes!("../../assets/icons/x.svg")),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{LINES, MIC_LINE};
    use core::prelude::v1::test;

    #[test]
    fn every_setting_has_its_icon() {
        let has = |name: &str| Icons.load(name).is_ok_and(|i| i.is_some());
        for line in LINES.iter().chain([&MIC_LINE]) {
            let name = of(line.label);
            assert!(name != "info" && has(name), "{name}");
        }
        for (_, function) in crate::settings::touch_choices(7) {
            assert!(of_choice(&function).is_some_and(has), "{function}");
        }
    }
}
