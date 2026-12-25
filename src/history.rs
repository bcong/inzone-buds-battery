//! 날마다 양쪽 이어폰이 얼마나 빨리 닳았는지. 왼쪽과 오른쪽을 견주는 데 쓴다.

use crate::drain::Reading;
use serde::{Deserialize, Serialize};

/// 이보다 오래 끊긴 사이는 쓰던 시간으로 치지 않는다
const GAP: i64 = 4 * 60;
const KEPT: usize = 60;
/// 배터리는 1% 단위로만 오므로 이만큼은 써야 하루의 속도로 보여 준다
const SHORTEST_DAY: i64 = 30 * 60;
/// 양쪽을 견주려면 이만큼은 써야 한다
const SHORTEST: i64 = 2 * 60 * 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Used {
    pub seconds: i64,
    pub percent: u32,
}

impl Used {
    /// 시간당 퍼센트
    fn rate(self, shortest: i64) -> Option<f64> {
        (self.seconds >= shortest).then(|| f64::from(self.percent) * 3600. / self.seconds as f64)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    /// 20261226처럼 이어 쓴 날짜
    pub date: u32,
    /// 왼쪽, 오른쪽
    pub buds: [Used; 2],
}

impl Day {
    pub fn rates(&self) -> [Option<f64>; 2] {
        self.buds.map(|used| used.rate(SHORTEST_DAY))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct History(Vec<Day>);

impl History {
    /// `last`는 이 값 바로 전에 받은 값이다. 충전돼 올랐거나 끊겼던 사이는 넘긴다.
    pub fn add(&mut self, date: u32, side: usize, last: Option<Reading>, now: Reading) {
        let Some(last) = last else { return };
        let seconds = now.at - last.at;
        if !(0..=GAP).contains(&seconds) || now.percent > last.percent || side > 1 {
            return;
        }
        if self.0.last().is_none_or(|day| day.date != date) {
            self.0.push(Day {
                date,
                ..Day::default()
            });
            let extra = self.0.len().saturating_sub(KEPT);
            self.0.drain(..extra);
        }
        if let Some(day) = self.0.last_mut() {
            day.buds[side].seconds += seconds;
            day.buds[side].percent += u32::from(last.percent - now.percent);
        }
    }

    /// 속도를 알 만큼 쓴 최근 며칠. 오래된 날이 먼저 온다.
    pub fn days(&self, most: usize) -> Vec<Day> {
        let enough = |day: &&Day| day.rates().iter().any(Option::is_some);
        let mut days: Vec<Day> = self
            .0
            .iter()
            .rev()
            .filter(enough)
            .take(most)
            .copied()
            .collect();
        days.reverse();
        days
    }

    /// 남아 있는 날 전체의 왼쪽, 오른쪽 속도. 아직 덜 썼으면 `None`.
    pub fn rates(&self) -> Option<[f64; 2]> {
        let mut total = [Used::default(); 2];
        for day in &self.0 {
            for (sum, used) in total.iter_mut().zip(day.buds) {
                sum.seconds += used.seconds;
                sum.percent += used.percent;
            }
        }
        Some([total[0].rate(SHORTEST)?, total[1].rate(SHORTEST)?])
    }
}

/// 견준 결과를 한 문장으로. 10% 안쪽 차이는 측정 오차로 본다.
pub fn verdict([left, right]: [f64; 2]) -> String {
    let (more, less, name) = if left >= right {
        (left, right, "왼쪽")
    } else {
        (right, left, "오른쪽")
    };
    if less <= 0. || more / less < 1.1 {
        return "양쪽이 비슷하게 닳습니다".into();
    }
    format!(
        "{name}이 {:.0}% 더 빨리 닳습니다",
        (more / less - 1.) * 100.
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1분마다 받은 값. `every`분에 1%씩 준다.
    fn wear(history: &mut History, date: u32, side: usize, minutes: i64, every: i64) {
        let at = |minute: i64| Reading {
            percent: 100 - (minute / every) as u8,
            at: minute * 60,
        };
        for minute in 1..=minutes {
            history.add(date, side, Some(at(minute - 1)), at(minute));
        }
    }

    #[test]
    fn compares_both_sides() {
        let mut history = History::default();
        wear(&mut history, 1, 0, 60, 5);
        wear(&mut history, 1, 1, 60, 6);
        assert_eq!(history.rates(), None);
        assert_eq!(history.days(14)[0].rates(), [Some(12.), Some(10.)]);
        wear(&mut history, 2, 0, 60, 5);
        wear(&mut history, 2, 1, 60, 6);
        let rates = history.rates().unwrap();
        assert_eq!(rates, [12., 10.]);
        assert_eq!(verdict(rates), "왼쪽이 20% 더 빨리 닳습니다");
        assert_eq!(verdict([10., 10.5]), "양쪽이 비슷하게 닳습니다");
    }

    #[test]
    fn leaves_out_charging_and_gaps() {
        let mut history = History::default();
        let at = |percent, at| Reading { percent, at };
        history.add(1, 0, None, at(50, 0));
        history.add(1, 0, Some(at(50, 0)), at(60, 60));
        history.add(1, 0, Some(at(60, 60)), at(40, 9000));
        assert!(history.0.is_empty());
        for date in 0..100 {
            wear(&mut history, date, 0, 30, 6);
        }
        assert_eq!(history.0.len(), KEPT);
        assert_eq!(history.days(14).last().map(|d| d.date), Some(99));
    }
}
