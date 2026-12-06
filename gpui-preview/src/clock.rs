//! Local display clock for sparse Windows media timeline snapshots.
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const FILETIME_UNIX_OFFSET: i128 = 116_444_736_000_000_000;
const TICKS_PER_MS: i64 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeline {
    pub position_ms: u64,
    pub duration_ms: u64,
    pub updated_ticks: Option<i64>,
    pub rate_milli: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayTimeline {
    pub elapsed_ms: u64,
    pub total_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    pub identity: (String, String, String, String),
    pub timeline: Timeline,
    pub playing: bool,
}

#[derive(Default)]
pub struct Clock {
    anchor: Option<Anchor>,
}

struct Anchor {
    observation: Observation,
    position_ms: u64,
    at: Instant,
}

fn scaled_ms(ms: u64, rate_milli: u32) -> u64 {
    (u128::from(ms) * u128::from(rate_milli) / 1000).min(u128::from(u64::MAX)) as u64
}

fn age_ms(updated: Option<i64>, wall: SystemTime) -> Option<u64> {
    let updated = updated.filter(|ticks| *ticks > 0)?;
    let now = wall.duration_since(UNIX_EPOCH).ok()?;
    let now_ticks = FILETIME_UNIX_OFFSET + i128::try_from(now.as_nanos() / 100).ok()?;
    let age_ticks = now_ticks - i128::from(updated);
    if age_ticks < 0 { return None; }
    u64::try_from(age_ticks / i128::from(TICKS_PER_MS)).ok()
}

impl Anchor {
    fn position(&self, now: Instant) -> u64 {
        let ms = now.saturating_duration_since(self.at).as_millis().min(u128::from(u64::MAX)) as u64;
        let t = self.observation.timeline;
        let extra = if self.observation.playing { scaled_ms(ms, t.rate_milli) } else { 0 };
        self.position_ms.saturating_add(extra).min(t.duration_ms)
    }
}

impl Clock {
    pub fn update(&mut self, observation: Option<Observation>, now: Instant, wall: SystemTime) -> Option<DisplayTimeline> {
        let Some(obs) = observation else { self.anchor = None; return None; };
        let t = obs.timeline;
        if t.duration_ms == 0 { self.anchor = None; return None; }
        if self.anchor.as_ref().map(|a| &a.observation) != Some(&obs) {
            let mut position = t.position_ms.min(t.duration_ms);
            // A status/rate transition without a fresh position must not reset
            // to a stale snapshot. Freeze/resume from the previous local clock.
            let same_sample = self.anchor.as_ref().filter(|a| {
                let old = a.observation.timeline;
                a.observation.identity == obs.identity && old.position_ms == t.position_ms
                    && old.duration_ms == t.duration_ms && old.updated_ticks == t.updated_ticks
            });
            if let Some(old) = same_sample {
                position = old.position(now);
            } else if obs.playing {
                // LastUpdatedTime is UTC, whereas subsequent ticks use Instant.
                // Ignore implausibly old samples instead of jumping to the end.
                if let Some(age) = age_ms(t.updated_ticks, wall).filter(|age| *age <= t.duration_ms) {
                    position = position.saturating_add(scaled_ms(age, t.rate_milli)).min(t.duration_ms);
                }
            }
            self.anchor = Some(Anchor { observation: obs, position_ms: position, at: now });
        }
        let a = self.anchor.as_ref()?;
        Some(DisplayTimeline { elapsed_ms: a.position(now), total_ms: t.duration_ms })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn sample(pos: u64, playing: bool) -> Observation {
        Observation { identity: ("source".into(), "song".into(), "artist".into(), "album".into()), playing,
            timeline: Timeline { position_ms: pos, duration_ms: 238_000, updated_ticks: None, rate_milli: 1000 } }
    }
    #[test]
    fn advances_freezes_resumes_and_resyncs() {
        let mut c = Clock::default(); let now = Instant::now(); let wall = UNIX_EPOCH;
        let mut tick = |o, s| c.update(o, now + Duration::from_secs(s), wall).map(|x| x.elapsed_ms);
        assert_eq!(tick(Some(sample(90_000, true)), 0), Some(90_000));
        assert_eq!(tick(Some(sample(90_000, true)), 3), Some(93_000));
        assert_eq!(tick(Some(sample(90_000, false)), 4), Some(94_000));
        assert_eq!(tick(Some(sample(90_000, false)), 9), Some(94_000));
        assert_eq!(tick(Some(sample(90_000, true)), 10), Some(94_000));
        assert_eq!(tick(Some(sample(90_000, true)), 12), Some(96_000));
        assert_eq!(tick(Some(sample(20_000, true)), 13), Some(20_000));
        let mut other = sample(0, true); other.identity.1 = "new song".into();
        assert_eq!(tick(Some(other), 14), Some(0));
        assert_eq!(tick(None, 15), None);
    }
    #[test]
    fn uses_timestamp_rate_and_caps_at_end() {
        let mut c = Clock::default(); let now = Instant::now();
        let wall = UNIX_EPOCH + Duration::from_secs(100);
        let mut obs = sample(230_000, true);
        obs.timeline.updated_ticks = Some(FILETIME_UNIX_OFFSET as i64 + 98 * 10_000_000);
        obs.timeline.rate_milli = 2000;
        assert_eq!(c.update(Some(obs.clone()), now, wall).unwrap().elapsed_ms, 234_000);
        assert_eq!(c.update(Some(obs), now + Duration::from_secs(10), wall).unwrap().elapsed_ms, 238_000);
    }
}
