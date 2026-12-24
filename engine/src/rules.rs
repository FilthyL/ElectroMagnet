//! What may run right now: the queue, seeding rules, slower hours, and
//! conditions such as Wi-Fi, which only the phone's app can judge.

use chrono::Timelike;
use serde_json::{Value, json};

/// Why a torrent that isn't paused still has to wait.
pub const TURN: &str = "turn";
/// Reasons the app may give for making everything wait.
pub const PHONE_REASONS: [&str; 4] = ["wifi", "charging", "battery", "vpn"];

#[derive(Debug, Clone, PartialEq)]
pub struct Rules {
    /// How many download at once. 0 for all of them.
    pub at_once: u32,
    /// Stop seeding once this many times the size was sent. 0 stops at once, below 0 never.
    pub ratio: f64,
    /// Stop seeding after this many minutes. Below 0 never.
    pub minutes: i64,
    /// Other speed limits for part of the day.
    pub night: bool,
    /// Minutes after midnight.
    pub from: u32,
    pub to: u32,
    pub night_down: i64,
    pub night_up: i64,
    /// For the app to judge, see `PHONE_REASONS`.
    pub wifi_only: bool,
    pub charging_only: bool,
    pub battery_saver: bool,
    pub vpn_only: bool,
    /// More connections for each torrent.
    pub max_seeds: bool,
    /// Whether the owner agreed to be reachable at their own address, without a VPN.
    pub direct: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            at_once: 0,
            ratio: -1.0,
            minutes: -1,
            night: false,
            from: 23 * 60,
            to: 7 * 60,
            night_down: -1,
            night_up: -1,
            wifi_only: false,
            charging_only: false,
            battery_saver: false,
            vpn_only: false,
            max_seeds: false,
            direct: false,
        }
    }
}

impl Rules {
    /// Takes over whatever makes sense, and keeps the rest as it is.
    pub fn change(&mut self, input: &Value, rate: impl Fn(&Value) -> i64) {
        let number = |key: &str| input.get(key).and_then(|v| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())).filter(|n| n.is_finite());
        let yes = |key: &str, now: &mut bool| if let Some(v) = input.get(key).and_then(Value::as_bool) { *now = v };
        if let Some(n) = number("atOnce") {
            self.at_once = n.clamp(0.0, 500.0) as u32;
        }
        if let Some(n) = number("seedRatio") {
            self.ratio = if n < 0.0 { -1.0 } else { n.min(10_000.0) };
        }
        if let Some(n) = number("seedMinutes") {
            self.minutes = if n < 0.0 { -1 } else { n.min(5_256_000.0) as i64 };
        }
        for (key, minute) in [("nightFrom", &mut self.from), ("nightTo", &mut self.to)] {
            if let Some(n) = number(key).filter(|n| (0.0..1440.0).contains(n)) {
                *minute = n as u32;
            }
        }
        for (key, limit) in [("nightDown", &mut self.night_down), ("nightUp", &mut self.night_up)] {
            if let Some(n) = input.get(key) {
                *limit = rate(n);
            }
        }
        yes("night", &mut self.night);
        yes("wifiOnly", &mut self.wifi_only);
        yes("chargingOnly", &mut self.charging_only);
        yes("batterySaver", &mut self.battery_saver);
        yes("vpnOnly", &mut self.vpn_only);
        yes("maxSeeds", &mut self.max_seeds);
        yes("direct", &mut self.direct);
        self.direct &= self.max_seeds; // has to be agreed to again each time
    }

    pub fn to_json(&self) -> Value {
        json!({
            "atOnce": self.at_once, "seedRatio": self.ratio, "seedMinutes": self.minutes,
            "night": self.night, "nightFrom": self.from, "nightTo": self.to, "nightDown": self.night_down, "nightUp": self.night_up,
            "wifiOnly": self.wifi_only, "chargingOnly": self.charging_only, "batterySaver": self.battery_saver, "vpnOnly": self.vpn_only,
            "maxSeeds": self.max_seeds, "direct": self.direct,
        })
    }

    /// Whether the router may be asked to let others connect. With a VPN that would
    /// bring nothing, and give away the address it hides. `None` if nobody knows.
    pub fn opens_port(&self, vpn: Option<bool>) -> bool {
        self.max_seeds && self.direct && !self.vpn_only && vpn == Some(false)
    }

    pub fn is_night(&self, minute: u32) -> bool {
        self.night
            && match self.from <= self.to {
                true => (self.from..self.to).contains(&minute),
                false => minute >= self.from || minute < self.to, // past midnight
            }
    }

    pub fn is_seeded_enough(&self, uploaded: u64, size: u64, minutes: u64) -> bool {
        (self.ratio >= 0.0 && uploaded as f64 >= size as f64 * self.ratio) || (self.minutes >= 0 && minutes >= self.minutes as u64)
    }
}

/// Minutes after midnight, where the phone is.
pub fn minute_now() -> u32 {
    let now = chrono::Local::now();
    now.hour() * 60 + now.minute()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nights_may_cross_midnight() {
        let mut rules = Rules { night: true, from: 23 * 60, to: 7 * 60, ..Default::default() };
        let at = |rules: &Rules| [22 * 60 + 59, 23 * 60, 0, 6 * 60 + 59, 7 * 60].map(|m| rules.is_night(m));
        assert_eq!(at(&rules), [false, true, true, true, false]);
        (rules.from, rules.to) = (0, 7 * 60);
        assert_eq!(at(&rules), [false, false, true, true, false]);
        rules.night = false;
        assert_eq!(at(&rules), [false; 5]);
    }

    #[test]
    fn a_port_is_only_opened_with_consent_and_without_a_vpn() {
        let mut rules = Rules::default();
        assert!(!rules.opens_port(Some(false)));
        rules.change(&json!({ "direct": true }), |_| 0);
        assert!(!rules.direct, "not without the switch");
        rules.change(&json!({ "maxSeeds": true }), |_| 0);
        assert!(!rules.opens_port(Some(false)), "not without consent");
        rules.change(&json!({ "direct": true }), |_| 0);
        assert!(rules.opens_port(Some(false)) && !rules.opens_port(Some(true)) && !rules.opens_port(None));
        rules.vpn_only = true;
        assert!(!rules.opens_port(Some(false)));
        rules.change(&json!({ "maxSeeds": false }), |_| 0);
        rules.change(&json!({ "maxSeeds": true, "vpnOnly": false }), |_| 0);
        assert!(!rules.opens_port(Some(false)), "consent ends with the switch");
    }

    #[test]
    fn seeding_stops_when_either_is_reached() {
        let rules = Rules { ratio: 2.0, minutes: 60, ..Default::default() };
        assert!(!rules.is_seeded_enough(199, 100, 59) && rules.is_seeded_enough(200, 100, 0) && rules.is_seeded_enough(0, 100, 60));
        assert!(Rules { ratio: 0.0, ..Default::default() }.is_seeded_enough(0, 100, 0));
        assert!(!Rules::default().is_seeded_enough(u64::MAX, 1, u64::MAX));
    }

    #[test]
    fn only_sensible_values_are_taken() {
        let mut rules = Rules::default();
        let rate = |v: &Value| v.as_i64().unwrap_or(-1);
        rules.change(&json!({ "atOnce": "3", "seedRatio": -7, "nightFrom": 5000, "nightTo": 360, "wifiOnly": true, "vpnOnly": "yes", "nightDown": 5 }), rate);
        assert_eq!(rules, Rules { at_once: 3, to: 360, wifi_only: true, night_down: 5, ..Default::default() });
        rules.change(&json!({ "atOnce": f64::MAX, "wifiOnly": false }), rate);
        assert_eq!((rules.at_once, rules.wifi_only), (500, false));
    }
}
