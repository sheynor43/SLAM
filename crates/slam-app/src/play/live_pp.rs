//! The pp of a running play (ADR-0252): a thread of its own calculates it, as the calculator
//! allocates and takes its time. The update thread sends it the judgements over a ring and
//! reads the last value from an atomic, without blocking.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use slam_osu::judgement::Statistics;
use slam_osu::stars::TimedPerformance;
use slam_osu::{ModSet, RulesProfile};
use slam_play::LivePp;

/// Judgements on their way; with the ring full the newest is kept for the next step.
const RING: usize = 256;
/// How long the thread sleeps with nothing to do.
const IDLE: Duration = Duration::from_millis(8);

#[derive(Debug, Clone, Copy)]
struct Judged {
    attempt: u32,
    object: u32,
    statistics: Statistics,
}

/// The update thread's end; dropping it ends the thread.
#[derive(Debug)]
pub struct PpLink {
    judged: rtrb::Producer<Judged>,
    /// The newest judgement the full ring did not take.
    unsent: Option<Judged>,
    /// The attempt in the high half; its pp plus one in the low one, 0 for none.
    shown: Arc<AtomicU64>,
}

impl LivePp for PpLink {
    fn judged(&mut self, attempt: u32, object: u32, statistics: &Statistics) {
        self.unsent = Some(Judged {
            attempt,
            object,
            statistics: *statistics,
        });
        self.retry();
    }

    fn retry(&mut self) {
        if let Some(judged) = self.unsent.take()
            && let Err(rtrb::PushError::Full(judged)) = self.judged.push(judged)
        {
            self.unsent = Some(judged);
        }
    }

    fn shown(&self, attempt: u32) -> Option<u32> {
        let value = self.shown.load(Ordering::Relaxed);
        let pp = value as u32;
        // Before an attempt's first judgement lazer shows a known 0.
        match (value >> 32) as u32 == attempt {
            true => pp.checked_sub(1),
            false => (pp > 0).then_some(0),
        }
    }
}

/// Starts calculating the pp of plays of the original `.osu` `bytes`; `None` when the thread
/// does not start.
pub fn spawn(bytes: Vec<u8>, mods: ModSet, profile: RulesProfile) -> Option<Box<dyn LivePp>> {
    let (judged, mut inbox) = rtrb::RingBuffer::<Judged>::new(RING);
    let shown = Arc::new(AtomicU64::new(0));
    let out = Arc::clone(&shown);
    let work = move || {
        let timed = match TimedPerformance::new(&bytes, &mods, profile, &|| inbox.is_abandoned()) {
            Ok(Some(timed)) => timed,
            Ok(None) => return,
            Err(e) => {
                tracing::warn!("live pp: {e}");
                return;
            }
        };
        drop(bytes);
        // Known from here on: 0 until something is judged.
        out.store(1, Ordering::Relaxed);
        loop {
            let mut last = None;
            while let Ok(judged) = inbox.pop() {
                last = Some(judged);
            }
            match last {
                Some(j) => {
                    let pp = timed.at(j.object as usize, &j.statistics).unwrap_or(0.0);
                    // `MidpointRounding.AwayFromZero`.
                    let pp = pp.round().clamp(0.0, 1e9) as u64 + 1;
                    out.store(u64::from(j.attempt) << 32 | pp, Ordering::Relaxed);
                }
                None if inbox.is_abandoned() => return,
                None => std::thread::sleep(IDLE),
            }
        }
    };
    std::thread::Builder::new()
        .name("slam-live-pp".into())
        .spawn(work)
        .inspect_err(|e| tracing::warn!("live pp: {e}"))
        .ok()?;
    Some(Box::new(PpLink {
        judged,
        unsent: None,
        shown,
    }))
}

/// Calculates on the caller's thread: for plays off real time (screenshots).
#[derive(Debug)]
struct AtOnce {
    timed: Arc<TimedPerformance>,
    shown: (u32, u32),
}

impl LivePp for AtOnce {
    fn judged(&mut self, attempt: u32, object: u32, statistics: &Statistics) {
        let pp = self.timed.at(object as usize, statistics).unwrap_or(0.0);
        self.shown = (attempt, pp.round() as u32);
    }

    fn shown(&self, attempt: u32) -> Option<u32> {
        Some(if self.shown.0 == attempt {
            self.shown.1
        } else {
            0
        })
    }
}

/// The pp of a play off real time by lazer's rules.
pub fn at_once(bytes: &[u8], mods: &ModSet) -> Option<Box<dyn LivePp>> {
    timed(bytes, mods).map(with)
}

/// What [`with`] needs of a beatmap: it takes a while, so keep it for the next play of it.
pub fn timed(bytes: &[u8], mods: &ModSet) -> Option<Arc<TimedPerformance>> {
    TimedPerformance::new(bytes, mods, RulesProfile::Lazer, &|| false)
        .inspect_err(|e| tracing::warn!("live pp: {e}"))
        .ok()?
        .map(Arc::new)
}

pub fn with(timed: Arc<TimedPerformance>) -> Box<dyn LivePp> {
    Box::new(AtOnce {
        timed,
        shown: (0, 0),
    })
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use slam_osu::judgement::HitResult;

    use super::*;

    const MAP: &[u8] = include_bytes!("../../../slam-osu/tests/data/slider-samples.osu");

    fn wait(link: &dyn LivePp, attempt: u32, done: impl Fn(Option<u32>) -> bool) -> Option<u32> {
        let start = Instant::now();
        while !done(link.shown(attempt)) {
            assert!(start.elapsed() < Duration::from_secs(20), "no answer");
            std::thread::sleep(Duration::from_millis(2));
        }
        link.shown(attempt)
    }

    #[test]
    fn the_pp_of_a_play_follows_its_judgements() {
        let mut link = spawn(MAP.to_vec(), ModSet::default(), RulesProfile::Lazer).unwrap();
        // Known once the beatmap is through, before anything is judged.
        assert_eq!(wait(&*link, 0, |pp| pp.is_some()), Some(0));
        let map = slam_osu::Beatmap::decode(MAP).unwrap();
        let last = map.hit_objects.len() as u32 - 1;
        let mut statistics = Statistics::default();
        for _ in 0..=last {
            statistics.apply(HitResult::Great);
        }
        link.judged(0, last, &statistics);
        let timed = TimedPerformance::new(MAP, &ModSet::default(), RulesProfile::Lazer, &|| false)
            .unwrap()
            .unwrap();
        let wanted = timed.at(last as usize, &statistics).unwrap().round() as u32;
        // A tiny beatmap may be worth nothing; the answer still has to be the calculator's.
        assert_eq!(wait(&*link, 0, |pp| pp == Some(wanted)), Some(wanted));
        // A new attempt starts at 0.
        assert_eq!(link.shown(1), Some(0));
    }

    #[test]
    fn the_newest_judgement_survives_a_full_ring() {
        let (judged, mut inbox) = rtrb::RingBuffer::new(2);
        let mut link = PpLink {
            judged,
            unsent: None,
            shown: Arc::new(AtomicU64::new(0)),
        };
        for object in 0..5 {
            link.judged(0, object, &Statistics::default());
        }
        assert_eq!(inbox.pop().unwrap().object, 0);
        link.retry();
        assert_eq!(inbox.pop().unwrap().object, 1);
        assert_eq!(inbox.pop().unwrap().object, 4);
        assert!(inbox.pop().is_err());
    }
}
