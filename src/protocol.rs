//! INZONE 동글의 HID 제어 채널 패킷. 설정을 바꾸는 SET은 `settings`가 확인한 항목과 값만 만든다.

use crate::settings::{self, Values};

pub const REPORT_SIZE: usize = 64;
const REPORT_ID: u8 = 0x02;
const GET: u8 = 0x01;
const SET: u8 = 0x02;
const RET: u8 = 0x10;
const NOTIFY: u8 = 0x20;
const TO_BUDS: u8 = 0x41;
const TO_DONGLE: u8 = 0x21;
const FROM_BUDS: u8 = 0x14;
const FROM_DONGLE: u8 = 0x12;

const LINK: u8 = 0x01;
pub const MODEL: u8 = 0x02;
pub const FIRMWARE: u8 = 0x03;
pub const BATTERY: u8 = 0x04;
/// 여러 설정을 한 번에 답하는 묶음
pub const PARTS: [u8; 3] = [0x06, 0x07, 0x08];

/// 0 왼쪽, 1 오른쪽, 2 케이스. 퍼센트가 `None`이면 지금 보고되지 않는 칸이다(케이스 안, 꺼짐).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Levels {
    pub percent: [Option<u8>; 3],
    pub charging: [bool; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub left: bool,
    pub right: bool,
}

impl Link {
    pub fn any(self) -> bool {
        self.left || self.right
    }
}

/// 연결 안 된 쪽의 칸은 `None`이다.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    /// 이어폰 색 번호
    pub color: Option<u8>,
    /// 왼쪽, 오른쪽, 동글의 일련번호
    pub serials: [Option<String>; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Battery(Levels),
    Link(Link),
    Model(Model),
    /// 왼쪽, 오른쪽, 동글의 펌웨어 버전
    Firmware([Option<String>; 3]),
    Settings(Values),
}

/// 검사를 통과한 패킷 하나
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet<'a> {
    from: u8,
    pub event: u8,
    pub transaction: u16,
    param: &'a [u8],
}

/// 연결 상태는 이어폰이 아니라 동글이 답한다. 무선을 쓰지 않아 자주 물어도 된다.
pub fn link_get(transaction: u16) -> [u8; REPORT_SIZE] {
    command(TO_DONGLE, LINK, GET, transaction, &[])
}

/// 이어폰이 답하므로 연결돼 있을 때만 답이 온다.
pub fn get(event: u8, transaction: u16) -> [u8; REPORT_SIZE] {
    command(TO_BUDS, event, GET, transaction, &[])
}

/// 바꿔도 되는 설정이 아니거나 값이 범위를 벗어나면 `None`
pub fn set(event: u8, value: &[u8], transaction: u16) -> Option<[u8; REPORT_SIZE]> {
    settings::writable(event, value).then(|| command(TO_BUDS, event, SET, transaction, value))
}

/// `param`은 한 보고서에 들어가는 50바이트 이하여야 한다.
fn command(address: u8, event: u8, kind: u8, transaction: u16, param: &[u8]) -> [u8; REPORT_SIZE] {
    let [low, high] = transaction.to_le_bytes();
    let size = param.len();
    let mut report = [0; REPORT_SIZE];
    report[..6].copy_from_slice(&[REPORT_ID, size as u8 + 12, 0x01, 0x00, 0xFC, size as u8 + 8]);
    report[6..13].copy_from_slice(&[0x96, 0xC3, address, event, kind, low, high]);
    report[13..13 + size].copy_from_slice(param);
    report[13 + size] = sum(&report[6..13 + size]);
    report
}

/// 응답과 알림만 읽는다. 다른 패킷, 잘린 패킷, 체크섬 오류는 `None`.
pub fn parse(report: &[u8]) -> Option<Packet<'_>> {
    let [REPORT_ID, length, rest @ ..] = report else {
        return None;
    };
    let packet = rest.get(..usize::from(*length))?;
    let (&check, packet) = packet.split_last()?;
    let [0x04, 0xFF, size, checked @ ..] = packet else {
        return None;
    };
    if usize::from(*size) != checked.len() + 1 || sum(checked) != check {
        return None;
    }
    match checked {
        [
            _,
            0x96,
            0xC3,
            from,
            event,
            RET | NOTIFY,
            low,
            high,
            param @ ..,
        ] => Some(Packet {
            from: *from,
            event: *event,
            transaction: u16::from_le_bytes([*low, *high]),
            param,
        }),
        _ => None,
    }
}

impl Packet<'_> {
    /// 이어폰이 보낸 것이면 참, 동글이 보낸 것이면 거짓
    pub fn is_buds(&self) -> bool {
        self.from == FROM_BUDS
    }

    pub fn reply(&self) -> Option<Reply> {
        match (self.from, self.event, self.param) {
            (FROM_DONGLE, LINK, [left, right]) => Some(Reply::Link(Link {
                left: *left == 1,
                right: *right == 1,
            })),
            (FROM_BUDS, BATTERY, [ls, l, rs, r, cs, c]) => {
                let percent = [*l, *r, *c].map(|p| (p <= 100).then_some(p));
                let charging = [*ls, *rs, *cs].map(|s| s == 1);
                Some(Reply::Battery(Levels { percent, charging }))
            }
            (FROM_BUDS, MODEL, info) if info.len() == 32 => {
                let color = if info[30] != 0 { info[30] } else { info[31] };
                Some(Reply::Model(Model {
                    color: (color != 0).then_some(color),
                    serials: [14, 22, 6].map(|at| serial(&info[at..at + 8])),
                }))
            }
            (FROM_BUDS, FIRMWARE, info) if info.len() == 12 => Some(Reply::Firmware(
                [0, 8, 4].map(|at| version(&info[at..at + 4])),
            )),
            (FROM_BUDS, event, param) => {
                let values = settings::read(event, param);
                (!values.is_empty()).then_some(Reply::Settings(values))
            }
            _ => None,
        }
    }
}

/// 연결 안 된 쪽은 0으로만 채워 온다.
fn serial(bytes: &[u8]) -> Option<String> {
    let text: String = bytes
        .iter()
        .map(|b| char::from(*b))
        .filter(char::is_ascii_alphanumeric)
        .collect();
    text.contains(|c| c != '0').then_some(text)
}

/// 주 버전 8비트, 부 버전 12비트, 빌드 12비트
fn version(bytes: &[u8]) -> Option<String> {
    let &[major, low, mixed, high] = bytes else {
        return None;
    };
    let minor = u16::from(mixed & 0x0F) << 8 | u16::from(low);
    let build = u16::from(high) << 4 | u16::from(mixed >> 4);
    (major != 0xFF && (major, minor, build) != (0, 0, 0))
        .then(|| format!("{major}.{minor}.{build}"))
}

fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |total, b| total.wrapping_add(*b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(hex: &str) -> Vec<u8> {
        let packet: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("16진수"))
            .collect();
        let mut report = vec![REPORT_ID, packet.len() as u8];
        report.extend(packet);
        report.resize(REPORT_SIZE, 0);
        report
    }

    fn reply(report: &[u8]) -> Option<Reply> {
        parse(report)?.reply()
    }

    // 실제 동글 두 개에서 받은 응답
    const REAL_BATTERY: &str = "04FF0F0096C3140410553300140016FF5F91";
    const REAL_LINKED: &str = "04FF0B0096C31201105533010106";
    const REAL_UNLINKED: &str = "04FF0B0096C31201105533000004";

    #[test]
    fn reads_real_replies() {
        let levels = Levels {
            percent: [Some(20), Some(22), Some(95)],
            charging: [false; 3],
        };
        assert_eq!(reply(&report(REAL_BATTERY)), Some(Reply::Battery(levels)));
        let link = |on| {
            Some(Reply::Link(Link {
                left: on,
                right: on,
            }))
        };
        assert_eq!(reply(&report(REAL_LINKED)), link(true));
        assert_eq!(reply(&report(REAL_UNLINKED)), link(false));
        // 일련번호는 0으로 바꾼 실제 모델 정보
        let model = report(
            "04FF290096C314021055330402FFFFFF0030303030303030303030303030303030303030303030303002028E",
        );
        assert_eq!(
            reply(&model),
            Some(Reply::Model(Model {
                color: Some(2),
                ..Default::default()
            }))
        );
        // 이어폰, 동글, 이어폰 순서로 온 펌웨어 3.0.4
        assert_eq!(
            reply(&report("04FF150096C31403105533030040000300400003004000D1")),
            Some(Reply::Firmware([(); 3].map(|()| Some("3.0.4".into()))))
        );
    }

    #[test]
    fn reads_charging_and_missing_bud() {
        // 왼쪽 충전 중 50%, 오른쪽은 보고 없음
        let mut r = report("04FF0F0096C31404105533013200FFFF5F00");
        r[19] = sum(&r[5..19]);
        let levels = Levels {
            percent: [Some(50), None, Some(95)],
            charging: [true, false, false],
        };
        assert_eq!(reply(&r), Some(Reply::Battery(levels)));
    }

    #[test]
    fn rejects_damaged_reports() {
        let mut bad = report(REAL_BATTERY);
        bad[16] ^= 1;
        assert_eq!(parse(&bad), None);
        for length in 0..19 {
            assert_eq!(parse(&report(REAL_BATTERY)[..length]), None);
        }
        assert_eq!(parse(&[0; REPORT_SIZE]), None);
        assert_eq!(parse(&[2, 255]), None);
    }

    #[test]
    fn builds_the_documented_request() {
        assert_eq!(
            get(BATTERY, 0x3355)[..14],
            [
                2, 12, 1, 0, 0xFC, 8, 0x96, 0xC3, 0x41, 4, 1, 0x55, 0x33, 0x27
            ]
        );
    }

    #[test]
    fn builds_only_known_settings() {
        // 이 순서로 보내 실제 이어폰이 받아들인 것을 확인했다
        let volume = set(0x21, &[0, 18, 0xFF], 0x5602).expect("음량");
        assert_eq!(
            volume[..17],
            [
                2, 15, 1, 0, 0xFC, 11, 0x96, 0xC3, 0x41, 0x21, 2, 2, 0x56, 0, 18, 0xFF, 0x26
            ]
        );
        // 펌웨어 업데이트, 모르는 항목, 범위를 벗어난 값
        assert_eq!(set(0xA0, &[0], 1), None);
        assert_eq!(set(0x89, &[0; 6], 1), None);
        assert_eq!(set(0x21, &[0, 31, 0xFF], 1), None);
        assert_eq!(set(0x21, &[0, 18], 1), None);
    }
}
