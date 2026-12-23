//! How fast something goes. The library looks at the last half second, in which
//! data from many people comes in bursts, so its number jumps up and down.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// What the speed shown is the average of: long enough to be steady, short enough to notice a change.
const SHOWN: Duration = Duration::from_secs(10);
/// What the time left is worked out from.
const KEPT: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Pace {
    /// How much had been received and sent at which moment.
    marks: VecDeque<(Instant, u64, u64)>,
}

impl Pace {
    /// To be called about once a second.
    pub fn mark(&mut self, at: Instant, down: u64, up: u64) {
        // The library starts counting at zero again after a break.
        if self.marks.back().is_some_and(|last| down < last.1 || up < last.2) {
            self.marks.clear();
        }
        self.marks.push_back((at, down, up));
        // One mark from before the time looked at stays, to cover all of it.
        while self.marks.get(1).is_some_and(|m| at.duration_since(m.0) >= KEPT) {
            self.marks.pop_front();
        }
    }

    pub fn stop(&mut self) {
        self.marks.clear();
    }

    /// Bytes a second, received and sent.
    pub fn speed(&self) -> (u64, u64) {
        self.over(SHOWN)
    }

    /// Bytes a second received, over a longer time.
    pub fn steady(&self) -> u64 {
        self.over(KEPT).0
    }

    fn over(&self, time: Duration) -> (u64, u64) {
        let Some(last) = self.marks.back() else { return (0, 0) };
        let first = self.marks.iter().rev().find(|m| last.0.duration_since(m.0) >= time).or(self.marks.front()).unwrap_or(last);
        let seconds = last.0.duration_since(first.0).as_secs_f64();
        if seconds < 0.1 {
            return (0, 0);
        }
        let rate = |from: u64, to: u64| ((to - from) as f64 / seconds).round() as u64;
        (rate(first.1, last.1), rate(first.2, last.2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paced(amounts: impl IntoIterator<Item = u64>) -> (Pace, Vec<u64>) {
        let (start, mut pace, mut total, mut shown) = (Instant::now(), Pace::default(), 0, Vec::new());
        for (second, amount) in amounts.into_iter().enumerate() {
            total += amount;
            pace.mark(start + Duration::from_secs(second as u64), total, total / 2);
            shown.push(pace.speed().0);
        }
        (pace, shown)
    }

    #[test]
    fn bursts_do_not_make_the_speed_jump() {
        // Twice as much in one second, nothing in the next.
        let (pace, shown) = paced((0..60).map(|s| if s % 2 == 0 { 2_000_000 } else { 0 }));
        assert!(shown[10..].iter().all(|s| (900_000..=1_100_000).contains(s)), "{shown:?}");
        assert!((950_000..=1_050_000).contains(&pace.steady()));
        assert!((450_000..=550_000).contains(&pace.speed().1));
    }

    #[test]
    fn it_starts_at_once_and_notices_a_change_within_ten_seconds() {
        let (_, shown) = paced([1000; 20].into_iter().chain([0; 12]));
        assert_eq!((shown[0], shown[1], shown[19]), (0, 1000, 1000));
        assert_eq!((shown[24], shown[29]), (500, 0), "{shown:?}");
    }

    #[test]
    fn counting_from_zero_again_is_no_problem() {
        let (mut pace, _) = paced([1000; 5]);
        let later = Instant::now() + Duration::from_secs(60);
        pace.mark(later, 10, 0);
        assert_eq!(pace.speed(), (0, 0));
        pace.mark(later + Duration::from_secs(1), 510, 0);
        assert_eq!(pace.speed(), (500, 0));
        pace.stop();
        assert_eq!((pace.speed(), pace.steady()), ((0, 0), 0));
    }

    #[test]
    fn it_only_remembers_what_it_needs() {
        let (pace, _) = paced([1; 500]);
        assert!(pace.marks.len() <= 32, "{}", pace.marks.len());
    }
}
