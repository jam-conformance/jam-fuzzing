//! Import time statistics, the same computation as `statistics.rs` of polkajam-fuzz.
//!
//! - The mean and the standard deviation use the Welford algorithm. The standard deviation is
//!   the sample standard deviation (n - 1).
//! - The percentiles use the nearest-rank method on the durations in whole microseconds, over the
//!   last 10 000 imports.

use crate::codec::Writer;
use serde::Serialize;
use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};

/// The maximum number of durations for the percentiles.
const MAX_PERCENTILE_SAMPLES: usize = 10_000;

#[derive(Clone, Debug, Default)]
struct Support {
    /// The sum of the squared differences from the mean.
    sum_squared_diffs: f64,
    /// The durations in microseconds, with their counts.
    durations: BTreeMap<u64, u32>,
    /// The durations of `durations` in the order of the imports.
    window: VecDeque<u64>,
}

/// The statistics of one side: the steps, the imports and the import times in milliseconds.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Statistics {
    pub steps: u64,
    pub imported: u64,
    pub import_max_step: u64,
    pub import_min: f64,
    pub import_max: f64,
    pub import_mean: f64,
    pub import_p50: f64,
    pub import_p75: f64,
    pub import_p90: f64,
    pub import_p99: f64,
    pub import_std_dev: f64,
    #[serde(skip)]
    support: Support,
}

impl Statistics {
    /// Adds a step. `import_duration` is the import time, or `None` when the import failed.
    pub fn update(&mut self, import_duration: Option<Duration>) {
        self.steps += 1;
        let Some(import_duration) = import_duration else {
            return;
        };
        let duration_ms = import_duration.as_secs_f64() * 1000.0;
        self.imported += 1;
        self.add_sample(duration_ms);

        if self.imported == 1 {
            self.import_min = duration_ms;
            self.import_max = duration_ms;
            self.import_max_step = self.steps;
            self.import_mean = duration_ms;
            self.import_p50 = duration_ms;
            self.import_p75 = duration_ms;
            self.import_p90 = duration_ms;
            self.import_p99 = duration_ms;
            self.import_std_dev = 0.0;
            return;
        }

        if duration_ms < self.import_min {
            self.import_min = duration_ms;
        }
        if duration_ms > self.import_max {
            self.import_max = duration_ms;
            self.import_max_step = self.steps;
        }
        let n = self.imported as f64;
        let delta = duration_ms - self.import_mean;
        self.import_mean += delta / n;
        let delta2 = duration_ms - self.import_mean;
        self.support.sum_squared_diffs += delta * delta2;

        self.import_p50 = self.percentile(50.0);
        self.import_p75 = self.percentile(75.0);
        self.import_p90 = self.percentile(90.0);
        self.import_p99 = self.percentile(99.0);
        self.import_std_dev = (self.support.sum_squared_diffs / (self.imported - 1) as f64).sqrt();
    }

    /// Adds a step without an import time: `steps`, and `imported` when `imported` is true.
    pub fn count(&mut self, imported: bool) {
        self.steps += 1;
        self.imported += imported as u64;
    }

    fn add_sample(&mut self, duration_ms: f64) {
        let key = (duration_ms * 1000.0) as u64;
        let support = &mut self.support;
        if support.window.len() == MAX_PERCENTILE_SAMPLES {
            if let Some(oldest) = support.window.pop_front() {
                if let Some(count) = support.durations.get_mut(&oldest) {
                    *count -= 1;
                    if *count == 0 {
                        support.durations.remove(&oldest);
                    }
                }
            }
        }
        support.window.push_back(key);
        *support.durations.entry(key).or_insert(0) += 1;
    }

    fn percentile(&self, percentile: f64) -> f64 {
        let total = self.support.window.len() as u32;
        if total == 0 {
            return 0.0;
        }
        let target_index = (percentile / 100.0 * (total - 1) as f64).round() as u32;
        let mut count = 0u32;
        for (&key, &key_count) in &self.support.durations {
            count += key_count;
            if count > target_index {
                return key as f64 / 1000.0;
            }
        }
        self.support
            .durations
            .keys()
            .last()
            .map_or(0.0, |&key| key as f64 / 1000.0)
    }

    pub fn encode(&self, w: &mut Writer) {
        w.u64(self.steps);
        w.u64(self.imported);
        w.u64(self.import_max_step);
        for value in [
            self.import_min,
            self.import_max,
            self.import_mean,
            self.import_p50,
            self.import_p75,
            self.import_p90,
            self.import_p99,
            self.import_std_dev,
        ] {
            w.f64(value);
        }
    }
}

impl std::fmt::Display for Statistics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "steps = {}", self.steps)?;
        writeln!(f, "imported = {}", self.imported)?;
        writeln!(f, "import_min = {:.2} ms", self.import_min)?;
        writeln!(f, "import_max = {:.2} ms", self.import_max)?;
        writeln!(f, "import_max_step = {}", self.import_max_step)?;
        writeln!(f, "import_mean = {:.2} ms", self.import_mean)?;
        writeln!(f, "import_p50 = {:.2} ms", self.import_p50)?;
        writeln!(f, "import_p75 = {:.2} ms", self.import_p75)?;
        writeln!(f, "import_p90 = {:.2} ms", self.import_p90)?;
        writeln!(f, "import_p99 = {:.2} ms", self.import_p99)?;
        write!(f, "import_std_dev = {:.2} ms", self.import_std_dev)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: f64) -> Option<Duration> {
        Some(Duration::from_secs_f64(value / 1000.0))
    }

    #[test]
    fn known_values() {
        let mut stats = Statistics::default();
        for value in [4.0, 1.0, 3.0, 2.0] {
            stats.update(ms(value));
        }
        stats.update(None);
        stats.update(ms(5.0));
        assert_eq!(stats.steps, 6);
        assert_eq!(stats.imported, 5);
        assert_eq!(stats.import_max_step, 6);
        assert!((stats.import_min - 1.0).abs() < 1e-9);
        assert!((stats.import_max - 5.0).abs() < 1e-9);
        assert!((stats.import_mean - 3.0).abs() < 1e-9);
        // Sample variance of 1..=5 is 2.5.
        assert!((stats.import_std_dev - 2.5f64.sqrt()).abs() < 1e-9);
        // Nearest rank on 5 samples: index round(p * 4). A percentile is in whole microseconds,
        // and the conversion to microseconds truncates.
        let close = |a: f64, b: f64| (a - b).abs() <= 0.001;
        assert!(close(stats.import_p50, 3.0), "{}", stats.import_p50);
        assert!(close(stats.import_p75, 4.0), "{}", stats.import_p75);
        assert!(close(stats.import_p90, 5.0), "{}", stats.import_p90);
        assert!(close(stats.import_p99, 5.0), "{}", stats.import_p99);
    }

    #[test]
    fn first_import() {
        let mut stats = Statistics::default();
        stats.update(None);
        stats.update(ms(2.5));
        assert_eq!(stats.import_max_step, 2);
        assert_eq!(stats.import_min, stats.import_max);
        assert_eq!(stats.import_std_dev, 0.0);
    }

    #[test]
    fn count_only() {
        let mut stats = Statistics::default();
        stats.count(true);
        stats.count(false);
        assert_eq!(
            (stats.steps, stats.imported, stats.import_max_step),
            (2, 1, 0)
        );
        assert_eq!(stats.import_mean, 0.0);
    }
}
