//! 이어폰 하나의 소모와 충전 속도. 소모는 1% 단위로만 보고되므로 퍼센트가 떨어진 순간끼리만 비교한다.
//! 케이스 안의 이어폰은 무선이 꺼져 아무것도 보내지 않으므로, 충전은 끊기기 전후의 값을 비교해 잰다.

use serde::{Deserialize, Serialize};

const GAP: i64 = 4 * 60;
const WINDOW: i64 = 90 * 60;
const SHORTEST: i64 = 5 * 60;
/// 재기 전에 쓰는 분당 충전 퍼센트. 소니 설명서의 "양쪽 완전 충전 약 2시간"에서 왔다.
const USUAL_CHARGE: f32 = 100.0 / 120.0;
/// 이보다 오래 끊겨 있었으면 그 사이 다른 곳에서 썼을 수 있어 속도로 쓰지 않는다
const LONGEST_CHARGE: i64 = 2 * 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    pub percent: u8,
    /// 유닉스 시각(초)
    pub at: i64,
}

/// 끊긴 동안 오른 양
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Charge {
    pub gained: u8,
    pub seconds: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Drain {
    /// 첫 항목은 관찰을 시작한 때, 나머지는 떨어진 순간
    steps: Vec<Reading>,
    seen: i64,
    /// 가장 최근에 잰 충전. 다시 줄기 시작하면 지운다.
    pub charged: Option<Charge>,
    /// 지금까지 잰 분당 충전 퍼센트
    charge_rate: Option<f32>,
}

impl Drain {
    /// `last`는 이 값 바로 전에 받은 값이다.
    pub fn add(&mut self, last: Option<Reading>, now: Reading) {
        if let Some(last) = last {
            self.measure_charge(last, now);
        }
        // 끊겼다 이어졌거나 충전돼 올랐으면 처음부터 다시 잰다
        if self.steps.last().is_some_and(|last| {
            now.percent > last.percent || !(0..=GAP).contains(&(now.at - self.seen))
        }) {
            self.steps.clear();
        }
        if self
            .steps
            .last()
            .is_none_or(|last| now.percent < last.percent)
        {
            self.steps.push(now);
        }
        while self.steps.len() > 3 && now.at - self.steps[1].at > WINDOW {
            self.steps.remove(0);
        }
        self.seen = now.at;
    }

    fn measure_charge(&mut self, last: Reading, now: Reading) {
        let seconds = now.at - last.at;
        if now.percent < last.percent {
            self.charged = None;
        }
        // 1%는 보고 오차일 수 있다
        if seconds < 60 || now.percent < last.percent.saturating_add(2) {
            return;
        }
        let gained = now.percent - last.percent;
        self.charged = Some(Charge { gained, seconds });
        // 다 찬 뒤 기다린 시간이 섞이면 실제보다 느리게 나오므로 덜 찬 것만 속도로 쓴다
        if now.percent < 100 && seconds <= LONGEST_CHARGE {
            let rate = f32::from(gained) * 60.0 / seconds as f32;
            self.charge_rate = Some(self.charge_rate.map_or(rate, |old| (old + rate) / 2.0));
        }
    }

    /// 케이스에 넣은 뒤 지금쯤의 퍼센트
    pub fn estimate(&self, last: Reading, now: i64) -> u8 {
        let minutes = (now - last.at).max(0) as f32 / 60.0;
        let rate = self.charge_rate.unwrap_or(USUAL_CHARGE);
        (f32::from(last.percent) + rate * minutes).min(100.0) as u8
    }

    /// 시간당 퍼센트. 아직 두 번 떨어지지 않았으면 `None`.
    pub fn per_hour(&self) -> Option<f64> {
        let [_, first, .., last] = self.steps.as_slice() else {
            return None;
        };
        let seconds = last.at - first.at;
        (seconds >= SHORTEST)
            .then(|| f64::from(first.percent - last.percent) * 3600.0 / seconds as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(drain: &mut Drain, start: i64, percents: &[u8]) {
        for (i, percent) in percents.iter().enumerate() {
            drain.add(
                None,
                Reading {
                    percent: *percent,
                    at: start + i as i64 * 60,
                },
            );
        }
    }

    #[test]
    fn measures_between_drops() {
        let mut d = Drain::default();
        // 6분마다 1% = 시간당 10%
        let falling: Vec<u8> = (0..30).map(|minute| 80 - (minute / 6) as u8).collect();
        feed(&mut d, 0, &falling[..12]);
        assert_eq!(d.per_hour(), None);
        feed(&mut d, 12 * 60, &falling[12..]);
        assert_eq!(d.per_hour(), Some(10.0));
    }

    #[test]
    fn restarts_after_charge_or_gap() {
        let mut d = Drain::default();
        feed(&mut d, 0, &[80, 79, 79, 79, 79, 79, 78]);
        assert!(d.per_hour().is_some());
        let mut charged = d.clone();
        feed(&mut charged, 420, &[90]);
        assert_eq!(charged.per_hour(), None);
        feed(&mut d, 7200, &[78]);
        assert_eq!(d.per_hour(), None);
    }

    #[test]
    fn measures_charge_across_a_docking() {
        let at = |percent, minute: i64| Reading {
            percent,
            at: minute * 60,
        };
        let mut d = Drain::default();
        d.add(None, at(40, 0));
        // 재기 전에는 12분에 10%
        assert_eq!(d.estimate(at(40, 0), 12 * 60), 50);
        // 10분 뒤 30% 올라 돌아왔다 = 분당 3%
        d.add(Some(at(40, 0)), at(70, 10));
        assert_eq!(
            d.charged,
            Some(Charge {
                gained: 30,
                seconds: 600
            })
        );
        assert_eq!(d.estimate(at(50, 20), 25 * 60), 65);
        assert_eq!(d.estimate(at(50, 20), 90 * 60), 100);
        // 다시 쓰면 충전 표시는 사라지고 속도는 남는다
        d.add(Some(at(70, 10)), at(69, 15));
        assert_eq!(d.charged, None);
        assert_eq!(d.estimate(at(50, 20), 25 * 60), 65);
    }

    #[test]
    fn does_not_learn_from_a_full_charge() {
        let mut d = Drain::default();
        d.add(
            Some(Reading { percent: 80, at: 0 }),
            Reading {
                percent: 100,
                at: 36_000,
            },
        );
        assert!(d.charged.is_some());
        assert_eq!(d.estimate(Reading { percent: 50, at: 0 }, 720), 60);
    }
}
