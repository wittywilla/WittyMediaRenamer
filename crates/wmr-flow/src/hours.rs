//! How many jobs may run, by the time of day.

use serde::{Deserialize, Serialize};

use crate::recipe::Hands;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub processor: u32,
    pub video_chip: u32,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { processor: 1, video_chip: 1 }
    }
}

impl Limits {
    pub fn of(self, h: Hands) -> u32 {
        match h {
            Hands::Processor => self.processor,
            Hands::VideoChip => self.video_chip,
        }
    }
}

/// From one time to another, on some days. One that ends before it begins goes on into the next morning.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Slot {
    /// 1 is Monday, 7 is Sunday. None: every day.
    pub days: Vec<u8>,
    /// `22:00`
    pub from: String,
    pub to: String,
    pub limits: Limits,
}

pub fn minute(s: &str) -> Option<u32> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    ((h < 24 && m < 60) || (h == 24 && m == 0)).then_some(h * 60 + m)
}

impl Slot {
    pub fn problem(&self) -> Option<String> {
        if self.days.iter().any(|d| !(1..=7).contains(d)) {
            return Some("Days are from 1, Monday, to 7, Sunday".into());
        }
        match (minute(&self.from), minute(&self.to)) {
            (Some(a), Some(b)) if a != b => None,
            _ => Some(format!("“{} to {}” isn't a time of day, such as 22:00 to 07:00", self.from, self.to)),
        }
    }

    /// `day` from 1 to 7, `at` in minutes since midnight.
    pub fn holds(&self, day: u8, at: u32) -> bool {
        let (Some(a), Some(b)) = (minute(&self.from), minute(&self.to)) else { return false };
        let on = |d: u8| self.days.is_empty() || self.days.contains(&d);
        let before = if day == 1 { 7 } else { day - 1 };
        if a < b { on(day) && (a..b).contains(&at) } else { (on(day) && at >= a) || (on(before) && at < b) }
    }
}

/// The first slot that holds decides. Outside all of them, the usual limits do.
pub fn limits(slots: &[Slot], usual: Limits, day: u8, at: u32) -> Limits {
    slots.iter().find(|s| s.holds(day, at)).map_or(usual, |s| s.limits)
}

/// A moment as the clock here shows it.
pub(crate) fn zoned(at: i64) -> jiff::ZonedDateTime {
    jiff::ZonedDateTime::new(jiff::Timestamp::from_second(at).unwrap_or_default(), jiff::tz::TimeZone::system())
}

/// The day of the week and the minute, here.
pub fn local(now: i64) -> (u8, u32) {
    let z = zoned(now);
    (z.weekday().to_monday_one_offset() as u8, z.hour() as u32 * 60 + z.minute() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_and_day() {
        let night = Slot {
            days: vec![5],
            from: "22:00".into(),
            to: "07:00".into(),
            limits: Limits { processor: 4, video_chip: 2 },
        };
        assert!(night.holds(5, 23 * 60) && night.holds(6, 60) && !night.holds(5, 60) && !night.holds(6, 23 * 60));
        assert!(!night.holds(5, 12 * 60) && !night.holds(6, 7 * 60));
        let never = Limits { processor: 0, video_chip: 0 };
        assert_eq!(limits(std::slice::from_ref(&night), never, 5, 22 * 60).processor, 4);
        assert_eq!(limits(std::slice::from_ref(&night), never, 5, 21 * 60), never);
        assert!(night.problem().is_none());
        for (a, b) in [("7", "8:00"), ("25:00", "8:00"), ("8:00", "8:00"), ("", "")] {
            assert!(Slot { from: a.into(), to: b.into(), ..night.clone() }.problem().is_some());
        }
        let sunday = Slot { days: vec![7], from: "20:00".into(), to: "02:00".into(), ..night };
        assert!(sunday.holds(1, 60));
    }
}
