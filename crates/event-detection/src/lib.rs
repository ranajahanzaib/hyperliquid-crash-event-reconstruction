//! Causal detection over completed five-minute observations.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

pub const BUCKET_MS: i64 = 300_000;
pub const EVENT_START_MS: i64 = 1_760_054_400_000;
pub const EVENT_END_MS: i64 = 1_760_140_800_000;
#[cfg(feature = "duckdb")]
pub mod storage;
pub const METHODOLOGY: &str = "Uses candles_5m, liquidation_metrics and market_aggressor_flow_5m. Trailing median and scaled MAD exclude the current bucket; two-sided CUSUM uses standardized returns. Synchronization is the share of observed markets below their running high by the configured percentage. Only completed buckets are used. Retrospective landmarks use the entire requested window.";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct DetectionConfig {
    pub market: String,
    pub lookback: usize,
    pub min_history: usize,
    pub return_z: f64,
    pub volume_z: f64,
    pub liquidation_z: f64,
    pub sync_drawdown_pct: f64,
    pub sync_fraction: f64,
    pub change_point_threshold: f64,
    pub change_point_drift: f64,
    pub sell_share: f64,
    pub sell_share_change: f64,
    pub stabilization_bars: usize,
    pub stabilization_return: f64,
    pub recovery_fraction: f64,
}

impl Default for DetectionConfig {
    fn default() -> Self {
        Self {
            market: "BTC".into(),
            lookback: 24,
            min_history: 12,
            return_z: 3.0,
            volume_z: 3.0,
            liquidation_z: 3.0,
            sync_drawdown_pct: 3.0,
            sync_fraction: 0.5,
            change_point_threshold: 8.0,
            change_point_drift: 0.5,
            sell_share: 0.65,
            sell_share_change: 0.1,
            stabilization_bars: 3,
            stabilization_return: 0.001,
            recovery_fraction: 0.25,
        }
    }
}

impl DetectionConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.market.is_empty()
            || self.market.len() > 64
            || !self
                .market
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ":-_/@.".contains(c))
        {
            return Err("market must be a valid market identifier".into());
        }
        if !(2..=288).contains(&self.lookback)
            || !(2..=self.lookback).contains(&self.min_history)
            || !(1..=288).contains(&self.stabilization_bars)
        {
            return Err("lookback and history must be 2–288, history no greater than lookback, and stabilization bars 1–288".into());
        }
        for (name, value) in [
            ("return_z", self.return_z),
            ("volume_z", self.volume_z),
            ("liquidation_z", self.liquidation_z),
            ("change_point_threshold", self.change_point_threshold),
        ] {
            if !value.is_finite() || value <= 0.0 || value > 100.0 {
                return Err(format!("{name} must be finite and in (0,100]"));
            }
        }
        if !self.sync_drawdown_pct.is_finite()
            || !(0.0..=100.0).contains(&self.sync_drawdown_pct)
            || self.sync_drawdown_pct == 0.0
            || !self.change_point_drift.is_finite()
            || !(0.0..=10.0).contains(&self.change_point_drift)
            || !self.stabilization_return.is_finite()
            || !(0.0..=1.0).contains(&self.stabilization_return)
        {
            return Err("invalid drawdown, change point drift, or stabilization return".into());
        }
        for (name, value) in [
            ("sync_fraction", self.sync_fraction),
            ("sell_share", self.sell_share),
            ("sell_share_change", self.sell_share_change),
            ("recovery_fraction", self.recovery_fraction),
        ] {
            if !value.is_finite() || !(0.0..=1.0).contains(&value) || value == 0.0 {
                return Err(format!("{name} must be in (0,1]"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum DetectionMode {
    Retrospective,
    PointInTime,
}

impl DetectionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Retrospective => "retrospective",
            Self::PointInTime => "point-in-time",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PhaseKind {
    PreCrashBaseline,
    PriceDeterioration,
    SellAcceleration,
    PeakLiquidation,
    MaximumDrawdown,
    Stabilization,
    PartialRecovery,
}

impl PhaseKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PreCrashBaseline => "pre-crash-baseline",
            Self::PriceDeterioration => "price-deterioration",
            Self::SellAcceleration => "sell-acceleration",
            Self::PeakLiquidation => "peak-liquidation",
            Self::MaximumDrawdown => "maximum-drawdown",
            Self::Stabilization => "stabilization",
            Self::PartialRecovery => "partial-recovery",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Observation {
    pub market: String,
    pub timestamp_ms: i64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub quote_volume: f64,
    pub liquidation_notional: f64,
    pub global_liquidation_notional: f64,
    pub buy_notional: Option<f64>,
    pub sell_notional: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Signal {
    pub timestamp_ms: i64,
    pub available_at_ms: i64,
    pub phase_available_at_ms: i64,
    pub close: f64,
    pub log_return: Option<f64>,
    pub return_z: Option<f64>,
    pub volume_z: Option<f64>,
    pub liquidation_z: Option<f64>,
    pub liquidation_notional: f64,
    pub global_liquidation_z: Option<f64>,
    pub global_liquidation_notional: f64,
    pub drawdown_pct: f64,
    pub sell_share: Option<f64>,
    pub sell_accelerating: bool,
    pub change_point: Option<&'static str>,
    pub change_point_stat: Option<f64>,
    pub synchronized_markets: usize,
    pub observed_markets: usize,
    pub sync_fraction: f64,
    pub phase: PhaseKind,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Phase {
    pub phase: PhaseKind,
    pub from_ms: i64,
    pub to_ms: i64,
    pub available_at_ms: i64,
    pub to_exclusive: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    pub kind: &'static str,
    pub scope: &'static str,
    pub timestamp_ms: i64,
    pub available_at_ms: i64,
    pub value: f64,
    pub threshold: Option<f64>,
    pub provenance: &'static str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectionReport {
    pub mode: DetectionMode,
    pub as_of_ms: i64,
    pub config: DetectionConfig,
    pub methodology: &'static str,
    pub signals: Vec<Signal>,
    pub phases: Vec<Phase>,
    pub annotations: Vec<Annotation>,
}

#[derive(Clone, Copy)]
struct Sample {
    ret: Option<f64>,
    volume: f64,
    liquidation: f64,
    global_liquidation: f64,
}

#[derive(Default)]
struct MarketState {
    previous: Option<(i64, f64, Option<f64>)>,
    peak: f64,
    history: VecDeque<Sample>,
    positive_sum: f64,
    negative_sum: f64,
}

struct Feature {
    ret: Option<f64>,
    return_z: Option<f64>,
    volume_z: Option<f64>,
    liquidation_z: Option<f64>,
    global_liquidation_z: Option<f64>,
    drawdown: f64,
    sell_share: Option<f64>,
    sell_accelerating: bool,
    change_point: Option<&'static str>,
    change_point_stat: Option<f64>,
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    if n.is_multiple_of(2) {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    } else {
        values[n / 2]
    }
}

fn robust_z(value: f64, mut history: Vec<f64>, min: usize, floor: f64) -> Option<f64> {
    if history.len() < min {
        return None;
    }
    let center = median(&mut history);
    for x in &mut history {
        *x = (*x - center).abs();
    }
    let scale = (1.4826 * median(&mut history)).max(floor);
    Some((value - center) / scale)
}

impl MarketState {
    fn observe(&mut self, o: &Observation, c: &DetectionConfig) -> Feature {
        let adjacent = self
            .previous
            .is_some_and(|(t, _, _)| t.checked_add(BUCKET_MS) == Some(o.timestamp_ms));
        if !adjacent {
            self.history.clear();
            self.positive_sum = 0.0;
            self.negative_sum = 0.0;
        }
        let ret = self
            .previous
            .filter(|_| adjacent)
            .map(|(_, close, _)| (o.close / close).ln());
        let sell_share = o
            .buy_notional
            .zip(o.sell_notional)
            .and_then(|(buy, sell)| ((buy + sell) > 0.0).then_some(sell / (buy + sell)));
        let sell_accelerating = sell_share
            .zip(self.previous.filter(|_| adjacent).and_then(|p| p.2))
            .is_some_and(|(now, before)| {
                now >= c.sell_share && now - before >= c.sell_share_change
            })
            && ret.is_some_and(|r| r < 0.0);
        let return_z = ret.and_then(|r| {
            robust_z(
                r,
                self.history.iter().filter_map(|s| s.ret).collect(),
                c.min_history,
                0.0005,
            )
        });
        let volume = o.quote_volume.ln_1p();
        let liquidation = o.liquidation_notional.ln_1p();
        let global_liquidation = o.global_liquidation_notional.ln_1p();
        let volume_z = robust_z(
            volume,
            self.history.iter().map(|s| s.volume).collect(),
            c.min_history,
            0.1,
        );
        let liquidation_z = robust_z(
            liquidation,
            self.history.iter().map(|s| s.liquidation).collect(),
            c.min_history,
            0.1,
        );
        let global_liquidation_z = robust_z(
            global_liquidation,
            self.history.iter().map(|s| s.global_liquidation).collect(),
            c.min_history,
            0.1,
        );
        let mut change_point = None;
        let mut change_point_stat = None;
        if let Some(z) = return_z {
            let z = z.clamp(-10.0, 10.0);
            self.positive_sum = (self.positive_sum + z - c.change_point_drift).max(0.0);
            self.negative_sum = (self.negative_sum - z - c.change_point_drift).max(0.0);
            if self.negative_sum >= c.change_point_threshold {
                change_point = Some("down");
                change_point_stat = Some(self.negative_sum);
            } else if self.positive_sum >= c.change_point_threshold {
                change_point = Some("up");
                change_point_stat = Some(self.positive_sum);
            }
            if change_point.is_some() {
                self.positive_sum = 0.0;
                self.negative_sum = 0.0;
            }
        }
        self.peak = self.peak.max(o.high);
        let drawdown = (o.low / self.peak - 1.0) * 100.0;
        self.history.push_back(Sample {
            ret,
            volume,
            liquidation,
            global_liquidation,
        });
        while self.history.len() > c.lookback {
            self.history.pop_front();
        }
        self.previous = Some((o.timestamp_ms, o.close, sell_share));
        Feature {
            ret,
            return_z,
            volume_z,
            liquidation_z,
            global_liquidation_z,
            drawdown,
            sell_share,
            sell_accelerating,
            change_point,
            change_point_stat,
        }
    }
}

/// Detect on completed buckets only. The cutoff is enforced before any state is updated.
pub fn detect(
    observations: &[Observation],
    config: DetectionConfig,
    mode: DetectionMode,
    as_of_ms: i64,
) -> Result<DetectionReport, String> {
    config.validate()?;
    let mut buckets: BTreeMap<i64, BTreeMap<&str, &Observation>> = BTreeMap::new();
    for o in observations {
        if o.timestamp_ms
            .checked_add(BUCKET_MS)
            .is_none_or(|end| end > as_of_ms)
        {
            continue;
        }
        if o.timestamp_ms.rem_euclid(BUCKET_MS) != 0
            || !o.high.is_finite()
            || !o.low.is_finite()
            || !o.close.is_finite()
            || o.low <= 0.0
            || o.high < o.low
            || o.close < o.low
            || o.close > o.high
            || !o.quote_volume.is_finite()
            || o.quote_volume < 0.0
            || !o.liquidation_notional.is_finite()
            || o.liquidation_notional < 0.0
            || !o.global_liquidation_notional.is_finite()
            || o.global_liquidation_notional < 0.0
            || [o.buy_notional, o.sell_notional]
                .into_iter()
                .flatten()
                .any(|v| !v.is_finite() || v < 0.0)
        {
            return Err(format!(
                "invalid observation for {} at {}",
                o.market, o.timestamp_ms
            ));
        }
        if buckets
            .entry(o.timestamp_ms)
            .or_default()
            .insert(&o.market, o)
            .is_some()
        {
            return Err(format!(
                "duplicate observation for {} at {}",
                o.market, o.timestamp_ms
            ));
        }
    }
    let mut states: BTreeMap<&str, MarketState> = BTreeMap::new();
    let mut signals = Vec::new();
    let mut started = false;
    let mut event_peak = 0.0f64;
    let mut event_low = f64::INFINITY;
    let mut stable = 0usize;
    let mut previous_phase = PhaseKind::PreCrashBaseline;
    let mut previous_time: Option<i64> = None;
    for (timestamp, markets) in buckets {
        let mut reference = None;
        let mut synchronized = 0;
        let observed = markets.len();
        for (market, o) in markets {
            let state = states.entry(market).or_default();
            let drawdown = if market == config.market {
                let f = state.observe(o, &config);
                let drawdown = f.drawdown;
                reference = Some((o, f, state.peak));
                drawdown
            } else {
                state.peak = state.peak.max(o.high);
                (o.low / state.peak - 1.0) * 100.0
            };
            if drawdown <= -config.sync_drawdown_pct {
                synchronized += 1;
            }
        }
        let Some((o, f, peak)) = reference else {
            continue;
        };
        let fraction = synchronized as f64 / observed as f64;
        let deterioration = f.ret.is_some_and(|r| r < 0.0)
            && (f.return_z.is_some_and(|z| z <= -config.return_z)
                || f.change_point == Some("down")
                || fraction >= config.sync_fraction);
        if !started && deterioration {
            started = true;
            event_peak = peak;
        }
        if previous_time.is_none_or(|t| t.checked_add(BUCKET_MS) != Some(timestamp)) {
            stable = 0;
        }
        let phase = if !started {
            PhaseKind::PreCrashBaseline
        } else {
            event_low = event_low.min(o.low);
            stable = if f.ret.is_some_and(|r| r >= -config.stabilization_return) {
                stable + 1
            } else {
                0
            };
            let recovered = event_peak > event_low
                && (o.close - event_low) / (event_peak - event_low) >= config.recovery_fraction;
            if stable >= config.stabilization_bars && recovered {
                PhaseKind::PartialRecovery
            } else if stable >= config.stabilization_bars {
                PhaseKind::Stabilization
            } else if matches!(
                previous_phase,
                PhaseKind::Stabilization | PhaseKind::PartialRecovery
            ) && !deterioration
                && !f.sell_accelerating
            {
                previous_phase
            } else if f.sell_accelerating {
                PhaseKind::SellAcceleration
            } else {
                PhaseKind::PriceDeterioration
            }
        };
        previous_phase = phase;
        previous_time = Some(timestamp);
        signals.push(Signal {
            timestamp_ms: timestamp,
            available_at_ms: timestamp + BUCKET_MS,
            phase_available_at_ms: timestamp + BUCKET_MS,
            close: o.close,
            log_return: f.ret,
            return_z: f.return_z,
            volume_z: f.volume_z,
            liquidation_z: f.liquidation_z,
            liquidation_notional: o.liquidation_notional,
            global_liquidation_z: f.global_liquidation_z,
            global_liquidation_notional: o.global_liquidation_notional,
            drawdown_pct: f.drawdown,
            sell_share: f.sell_share,
            sell_accelerating: f.sell_accelerating,
            change_point: f.change_point,
            change_point_stat: f.change_point_stat,
            synchronized_markets: synchronized,
            observed_markets: observed,
            sync_fraction: fraction,
            phase,
        });
    }
    let mut annotations = Vec::new();
    for s in &signals {
        let mut add = |kind, value, threshold, provenance, scope| {
            annotations.push(Annotation {
                kind,
                scope,
                timestamp_ms: s.timestamp_ms,
                available_at_ms: s.available_at_ms,
                value,
                threshold,
                provenance,
            })
        };
        if let Some(z) = s.return_z.filter(|z| z.abs() >= config.return_z) {
            add(
                "return-anomaly",
                z,
                Some(config.return_z),
                "candles_5m.close: trailing median and MAD of observed log returns.",
                "reference-market",
            );
        }
        if let Some(z) = s.volume_z.filter(|z| *z >= config.volume_z) {
            add(
                "volume-intensity",
                z,
                Some(config.volume_z),
                "candles_5m.quote_volume: trailing median and MAD of log1p quote volume.",
                "reference-market",
            );
        }
        if let Some(z) = s.liquidation_z.filter(|z| *z >= config.liquidation_z) {
            add(
                "liquidation-anomaly",
                z,
                Some(config.liquidation_z),
                "liquidation_metrics.notional: trailing median and MAD of log1p notional.",
                "reference-market",
            );
        }
        if let Some(z) = s
            .global_liquidation_z
            .filter(|z| *z >= config.liquidation_z)
        {
            add(
                "global-liquidation-anomaly",
                z,
                Some(config.liquidation_z),
                "liquidation_metrics.notional: trailing median and MAD of log1p notional across markets.",
                "all-markets",
            );
        }
        if s.sync_fraction >= config.sync_fraction {
            add(
                "drawdown-synchronization",
                s.sync_fraction,
                Some(config.sync_fraction),
                "candles_5m: share of observed markets with running-high drawdown beyond threshold.",
                "all-markets",
            );
        }
        if let Some(direction) = s.change_point {
            add(
                if direction == "down" {
                    "change-point-down"
                } else {
                    "change-point-up"
                },
                s.change_point_stat.unwrap_or(config.change_point_threshold),
                Some(config.change_point_threshold),
                "candles_5m.close: two-sided CUSUM of trailing standardized returns.",
                "reference-market",
            );
        }
        if s.sell_accelerating {
            add(
                "sell-acceleration",
                s.sell_share.unwrap_or(0.0),
                Some(config.sell_share),
                "market_aggressor_flow_5m: increase in crossed sell notional share during a negative return.",
                "reference-market",
            );
        }
    }
    if mode == DetectionMode::Retrospective
        && let Some(start) = signals
            .iter()
            .position(|s| s.phase != PhaseKind::PreCrashBaseline)
    {
        if let Some((i, s)) = signals
            .iter()
            .enumerate()
            .skip(start)
            .min_by(|a, b| a.1.drawdown_pct.total_cmp(&b.1.drawdown_pct))
            && s.drawdown_pct < 0.0
        {
            annotations.push(Annotation {
                kind: "maximum-drawdown",
                scope: "reference-market",
                timestamp_ms: s.timestamp_ms,
                available_at_ms: as_of_ms,
                value: s.drawdown_pct,
                threshold: None,
                provenance: "Deepest observed running-high drawdown in the detected window.",
            });
            signals[i].phase = PhaseKind::MaximumDrawdown;
            signals[i].phase_available_at_ms = as_of_ms;
        }
        if let Some((i, s)) = signals.iter().enumerate().skip(start).max_by(|a, b| {
            a.1.global_liquidation_notional
                .total_cmp(&b.1.global_liquidation_notional)
        }) && s.global_liquidation_notional > 0.0
        {
            annotations.push(Annotation { kind: "peak-liquidation", scope: "all-markets", timestamp_ms: s.timestamp_ms,
                    available_at_ms: as_of_ms, value: s.global_liquidation_notional, threshold: None,
                    provenance: "liquidation_metrics.notional: largest all-market liquidation bucket after detection." });
            if signals[i].phase != PhaseKind::MaximumDrawdown {
                signals[i].phase = PhaseKind::PeakLiquidation;
                signals[i].phase_available_at_ms = as_of_ms;
            }
        }
    }
    let mut phases: Vec<Phase> = Vec::new();
    for s in &signals {
        if let Some(p) = phases.last_mut()
            && p.phase == s.phase
            && p.to_ms == s.timestamp_ms
        {
            p.to_ms = s.available_at_ms;
        } else {
            let landmark = matches!(
                s.phase,
                PhaseKind::MaximumDrawdown | PhaseKind::PeakLiquidation
            );
            phases.push(Phase {
                phase: s.phase,
                from_ms: s.timestamp_ms,
                to_ms: s.available_at_ms,
                available_at_ms: if landmark {
                    as_of_ms
                } else {
                    s.available_at_ms
                },
                to_exclusive: true,
            });
        }
    }
    for i in 0..phases.len() {
        phases[i].available_at_ms = if mode == DetectionMode::Retrospective {
            as_of_ms
        } else if i + 1 < phases.len() {
            phases[i + 1].from_ms + BUCKET_MS
        } else {
            phases[i].to_ms
        };
    }
    Ok(DetectionReport {
        mode,
        as_of_ms,
        config,
        methodology: METHODOLOGY,
        signals,
        phases,
        annotations,
    })
}
