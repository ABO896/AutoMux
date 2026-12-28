//! What each switched-on macro has done since it was switched on: how often it
//! fired, how long it ran, how fast. Drives "stop after…" and the live numbers.

use super::MacroOptions;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use tokio::time::Instant;
use uuid::Uuid;

/// Fires the live rate is averaged over.
const RATE_WINDOW: usize = 20;

#[derive(Default)]
struct Run {
    count: u32,
    /// Running time before the current stretch. Waiting for the target app or
    /// having the engine off does not count.
    earlier: Duration,
    /// Set while the macro is really running.
    since: Option<Instant>,
    recent: VecDeque<Instant>,
}

/// Sent to the UI in a `macro-stats` event.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunStats {
    pub id: Uuid,
    pub count: u32,
    /// Measured, not configured. `None` until there is enough to measure.
    pub per_second: Option<f64>,
    /// The macro just reached its own "stop after" limit.
    pub finished: bool,
}

#[derive(Default)]
pub struct Runs(HashMap<Uuid, Run>);

impl Runs {
    pub fn set_running(&mut self, id: Uuid, running: bool, now: Instant) {
        if running {
            self.0.entry(id).or_default().since.get_or_insert(now);
        } else if let Some(run) = self.0.get_mut(&id) {
            if let Some(since) = run.since.take() {
                run.earlier += now.saturating_duration_since(since);
            }
            run.recent.clear();
        }
    }

    pub fn pause_all(&mut self, now: Instant) {
        let ids: Vec<Uuid> = self.0.keys().copied().collect();
        for id in ids {
            self.set_running(id, false, now);
        }
    }

    /// The next time it runs, the macro starts counting from zero.
    pub fn forget(&mut self, id: &Uuid) {
        self.0.remove(id);
    }

    pub fn retain(&mut self, keep: impl Fn(&Uuid) -> bool) {
        self.0.retain(|id, _| keep(id));
    }

    pub fn any_running(&self) -> bool {
        self.0.values().any(|run| run.since.is_some())
    }

    /// Count one fire. Returns whether that was the last one allowed.
    pub fn record(&mut self, id: Uuid, options: &MacroOptions, now: Instant) -> bool {
        let run = self.0.entry(id).or_default();
        run.count = run.count.saturating_add(1);
        if run.recent.len() == RATE_WINDOW {
            run.recent.pop_front();
        }
        run.recent.push_back(now);
        options.max_count.is_some_and(|max| run.count >= max)
    }

    /// When a running macro with these options has used up its time.
    pub fn deadline(&self, id: &Uuid, options: &MacroOptions) -> Option<Instant> {
        let run = self.0.get(id)?;
        let left = Duration::from_millis(options.max_duration_ms?).saturating_sub(run.earlier);
        run.since?.checked_add(left)
    }

    pub fn stats(&self, id: &Uuid, finished: bool, now: Instant) -> Option<RunStats> {
        let run = self.0.get(id)?;
        let per_second = match (run.recent.front(), run.recent.back()) {
            (Some(first), Some(last)) if run.recent.len() >= 3 => {
                let span = last.duration_since(*first).as_secs_f64();
                let gap = span / (run.recent.len() - 1) as f64;
                // Falls towards zero if the macro stops firing.
                let idle = now.saturating_duration_since(*last).as_secs_f64();
                Some(1.0 / if idle > gap * 3.0 { idle } else { gap })
            }
            _ => None,
        };
        Some(RunStats { id: *id, count: run.count, per_second, finished })
    }

    pub fn running_stats(&self, now: Instant) -> Vec<RunStats> {
        self.0
            .iter()
            .filter(|(_, run)| run.since.is_some())
            .filter_map(|(id, _)| self.stats(id, false, now))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn count_limit_survives_waiting_and_resets_when_forgotten() {
        let (id, now) = (Uuid::new_v4(), Instant::now());
        let options = MacroOptions { max_count: Some(3), ..Default::default() };
        let mut runs = Runs::default();
        runs.set_running(id, true, now);
        assert!(!runs.record(id, &options, now));
        assert!(!runs.record(id, &options, now));
        runs.set_running(id, false, now);
        runs.set_running(id, true, now);
        assert!(runs.record(id, &options, now), "waiting must not restart the count");
        runs.forget(&id);
        assert!(!runs.record(id, &options, now));
    }

    #[test]
    fn duration_only_counts_time_spent_running() {
        let (id, start) = (Uuid::new_v4(), Instant::now());
        let options = MacroOptions { max_duration_ms: Some(10_000), ..Default::default() };
        let mut runs = Runs::default();
        assert_eq!(runs.deadline(&id, &options), None);
        runs.set_running(id, true, start);
        // Reevaluated while already running: must not extend the time.
        runs.set_running(id, true, start + SECOND);
        assert_eq!(runs.deadline(&id, &options), Some(start + 10 * SECOND));
        runs.set_running(id, false, start + 4 * SECOND);
        assert_eq!(runs.deadline(&id, &options), None);
        runs.set_running(id, true, start + 100 * SECOND);
        assert_eq!(runs.deadline(&id, &options), Some(start + 106 * SECOND));
        assert_eq!(runs.deadline(&id, &MacroOptions::default()), None);
    }

    #[test]
    fn rate_is_measured_from_recent_fires() {
        let (id, start) = (Uuid::new_v4(), Instant::now());
        let mut runs = Runs::default();
        runs.set_running(id, true, start);
        let at = |i: u32| start + i * Duration::from_millis(100);
        runs.record(id, &MacroOptions::default(), at(0));
        assert_eq!(runs.stats(&id, false, at(0)).unwrap().per_second, None);
        for i in 1..50 {
            runs.record(id, &MacroOptions::default(), at(i));
        }
        let stats = runs.stats(&id, false, at(49)).unwrap();
        assert_eq!(stats.count, 50);
        assert!((stats.per_second.unwrap() - 10.0).abs() < 0.01);
        let stalled = runs.stats(&id, false, at(49) + 5 * SECOND).unwrap();
        assert!(stalled.per_second.unwrap() < 0.5);
    }
}
