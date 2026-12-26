//! The health graph a replay keeps, its "life bar": lazer's `ScoreInfo.HealthGraph` as
//! `LegacyScoreEncoder` writes it and `LegacyScoreDecoder` reads it back.

/// Points closer than this to the last one written are left out, but for the last.
const MIN_GAP_MS: f64 = 2000.0;

/// The life bar of a play, kept as the judgements come: the points lazer writes of its
/// health graph (one per judgement before a fail): the first, every one more than 2000 ms
/// after the last written, and the last.
///
/// [`LifeBar::with_capacity`] allocates; [`LifeBar::push`] does not while the points fit.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LifeBar {
    written: Vec<(f64, f64)>,
    /// The newest point, if it was not written.
    last: Option<(f64, f64)>,
}

impl LifeBar {
    /// A life bar with room for a play spanning `span` ms of gameplay time.
    pub fn with_capacity(span: f64) -> LifeBar {
        let points = (span.max(0.0) / MIN_GAP_MS).ceil() as usize + 4;
        LifeBar {
            written: Vec::with_capacity(points),
            last: None,
        }
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Scoring/Legacy/LegacyScoreEncoder.cs (getHpGraphFormatted)
    /// Takes the `health` (0..=1) after a judgement at gameplay `time`.
    pub fn push(&mut self, time: f64, health: f64) {
        let gap = match self.written.last() {
            Some(&(last_time, _)) => time - last_time > MIN_GAP_MS,
            None => true,
        };
        if gap && self.written.len() < self.written.capacity() {
            self.written.push((time, health));
            self.last = None;
        } else {
            self.last = Some((time, health));
        }
    }

    /// An empty life bar with the same room.
    pub fn spare(&self) -> LifeBar {
        LifeBar {
            written: Vec::with_capacity(self.written.capacity()),
            last: None,
        }
    }

    /// Forgets the attempt, keeping the memory.
    pub fn clear(&mut self) {
        self.written.clear();
        self.last = None;
    }

    /// The points written, the last one included. Allocates.
    pub fn points(&self) -> Vec<(f64, f64)> {
        let mut points = self.written.clone();
        points.extend(self.last);
        points
    }

    // Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Scoring/Legacy/LegacyScoreEncoder.cs (getHpGraphFormatted)
    /// The life bar as a replay writes it: `time|health,` for each point, both rounded to two
    /// decimals. Empty without points. Allocates.
    pub fn format(&self) -> String {
        let mut text = String::new();
        for (time, health) in self.points() {
            text.push_str(&format!(
                "{}|{},",
                invariant(crate::dotnet::round_digits(time, 2)),
                invariant(crate::dotnet::round_digits(health, 2))
            ));
        }
        text
    }
}

/// .NET's `double.ToString(CultureInfo.InvariantCulture)`: the shortest text that reads
/// back, which Rust's `Display` also writes (in plain notation for a life bar's values).
fn invariant(value: f64) -> String {
    format!("{value}")
}

// Ported from osu!lazer 2026.1215.0-lazer: osu.Game/Scoring/Legacy/LegacyScoreDecoder.cs (readHealthGraph)
/// The points of a replay's life bar, as lazer reads them: blank entries skipped, each
/// number read as a `decimal` and narrowed to `float`. `None` where lazer throws.
pub fn parse(text: &str) -> Option<Vec<(f32, f32)>> {
    let mut points = Vec::new();
    if text.trim().is_empty() {
        return Some(points);
    }
    for point in text.split(',') {
        if point.trim().is_empty() {
            continue;
        }
        let mut values = point.split('|');
        let time = values.next()?.trim().parse::<f64>().ok()?;
        let health = values.next()?.trim().parse::<f64>().ok()?;
        points.push((time as f32, health as f32));
    }
    Some(points)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_the_last_and_one_point_in_two_seconds_are_written() {
        let mut bar = LifeBar::with_capacity(10_000.0);
        for (time, health) in [
            (1000.0, 1.0),
            (1500.0, 0.98),
            (3001.0, 0.9),
            (3500.0, 0.95),
            (5001.0, 0.8),
            (5100.0, 0.8),
            (5200.0, 0.756_789),
        ] {
            bar.push(time, health);
        }
        assert_eq!(
            bar.points(),
            [
                (1000.0, 1.0),
                (3001.0, 0.9),
                (5100.0, 0.8),
                (5200.0, 0.756_789)
            ]
        );
        // 5001 is exactly 2000 ms after 3001: not more, so 5100 is the next one written.
        assert_eq!(bar.format(), "1000|1,3001|0.9,5100|0.8,5200|0.76,");
        // Read back: the same points, as floats.
        assert_eq!(
            parse(&bar.format()).unwrap(),
            [(1000.0, 1.0), (3001.0, 0.9), (5100.0, 0.8), (5200.0, 0.76)]
        );
        // A last point that was written is not written twice; the unwritten one before it
        // is no longer the last.
        bar.push(7300.0, 0.7);
        assert_eq!(bar.points().last(), Some(&(7300.0, 0.7)));
        assert_eq!(bar.points().len(), 4);
        bar.clear();
        assert_eq!(bar.format(), "");
        assert_eq!(parse("").unwrap(), []);
        assert_eq!(parse(" ,1.25|0.5, ").unwrap(), [(1.25, 0.5)]);
        assert_eq!(parse("1.25"), None);
    }

    #[test]
    fn times_and_health_are_rounded_half_to_even() {
        let mut bar = LifeBar::with_capacity(1000.0);
        bar.push(1234.567, 0.125);
        assert_eq!(bar.format(), "1234.57|0.12,");
    }
}
