//! INZONE 동글의 HID 제어 채널 패킷. 읽기(GET)만 만들고, 설정을 바꾸는 SET은 일부러 두지 않는다.

pub const REPORT_SIZE: usize = 64;
const REPORT_ID: u8 = 0x02;
const GET: u8 = 0x01;
const RET: u8 = 0x10;
const NOTIFY: u8 = 0x20;
const LINK: u8 = 0x01;
const MODEL: u8 = 0x02;
const BATTERY: u8 = 0x04;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Battery(Levels),
    Link(Link),
    /// 이어폰 색 번호
    Color(u8),
}

pub fn battery_get(transaction: u16) -> [u8; REPORT_SIZE] {
    request(0x41, BATTERY, transaction)
}

/// 색이 든 모델 정보. 이어폰이 답하므로 연결돼 있을 때만 온다.
pub fn model_get(transaction: u16) -> [u8; REPORT_SIZE] {
    request(0x41, MODEL, transaction)
}

/// 연결 상태는 이어폰이 아니라 동글이 답한다. 무선을 쓰지 않아 자주 물어도 된다.
pub fn link_get(transaction: u16) -> [u8; REPORT_SIZE] {
    request(0x21, LINK, transaction)
}

fn request(address: u8, event: u8, transaction: u16) -> [u8; REPORT_SIZE] {
    let [low, high] = transaction.to_le_bytes();
    let body = [0x96, 0xC3, address, event, GET, low, high];
    let mut report = [0; REPORT_SIZE];
    report[..6].copy_from_slice(&[REPORT_ID, 12, 0x01, 0x00, 0xFC, 8]);
    report[6..13].copy_from_slice(&body);
    report[13] = sum(&body);
    report
}

/// 배터리, 연결 상태, 모델 정보의 응답·알림만 읽는다. 다른 패킷, 잘린 패킷, 체크섬 오류는 `None`.
pub fn parse(report: &[u8]) -> Option<Reply> {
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
            0x14,
            BATTERY,
            RET | NOTIFY,
            _,
            _,
            ls,
            l,
            rs,
            r,
            cs,
            c,
        ] => {
            let percent = [*l, *r, *c].map(|p| (p <= 100).then_some(p));
            let charging = [*ls, *rs, *cs].map(|s| s == 1);
            Some(Reply::Battery(Levels { percent, charging }))
        }
        [_, 0x96, 0xC3, 0x12, LINK, RET | NOTIFY, _, _, left, right] => Some(Reply::Link(Link {
            left: *left == 1,
            right: *right == 1,
        })),
        // 끝의 두 바이트가 왼쪽·오른쪽 색이고, 연결 안 된 쪽은 0이다
        [_, 0x96, 0xC3, 0x14, MODEL, RET | NOTIFY, _, _, info @ ..] if info.len() == 32 => {
            let color = if info[30] != 0 { info[30] } else { info[31] };
            (color != 0).then_some(Reply::Color(color))
        }
        _ => None,
    }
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
        assert_eq!(parse(&report(REAL_BATTERY)), Some(Reply::Battery(levels)));
        let link = |on| {
            Some(Reply::Link(Link {
                left: on,
                right: on,
            }))
        };
        assert_eq!(parse(&report(REAL_LINKED)), link(true));
        assert_eq!(parse(&report(REAL_UNLINKED)), link(false));
        // 일련번호는 0으로 바꾼 실제 모델 정보
        let model = report(
            "04FF290096C314021055330402FFFFFF0030303030303030303030303030303030303030303030303002028E",
        );
        assert_eq!(parse(&model), Some(Reply::Color(2)));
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
        assert_eq!(parse(&r), Some(Reply::Battery(levels)));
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
            battery_get(0x3355)[..14],
            [
                2, 12, 1, 0, 0xFC, 8, 0x96, 0xC3, 0x41, 4, 1, 0x55, 0x33, 0x27
            ]
        );
    }
}
