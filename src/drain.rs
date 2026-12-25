//! 시간당 소모량. 1% 단위로만 보고되므로 퍼센트가 떨어진 순간끼리만 비교한다.

use serde::{Deserialize, Serialize};

const GAP: i64 = 4 * 60;
const WINDOW: i64 = 90 * 60;
const SHORTEST: i64 = 5 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    pub percent: u8,
    /// 유닉스 시각(초)
    pub at: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Drain {
    /// 첫 항목은 관찰을 시작한 때, 나머지는 떨어진 순간
    steps: Vec<Reading>,
    seen: i64,
}

impl Drain {
    pub fn add(&mut self, now: Reading) {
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
            drain.add(Reading {
                percent: *percent,
                at: start + i as i64 * 60,
            });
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
}
