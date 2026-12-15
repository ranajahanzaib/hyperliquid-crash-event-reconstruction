use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Execution {
    pub trade_id: u64,
    pub timestamp_ms: i64,
    pub market: String,
    pub price: f64,
    pub size: f64,
    pub crossed: bool,
    pub is_liquidation: bool,
    pub liquidation_method: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Candle {
    pub market: String,
    pub timestamp_ms: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub base_volume: f64,
    pub quote_volume: f64,
    pub trade_count: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PositionSide {
    Long,
    Short,
    Unknown,
}

pub fn bucket_start(timestamp_ms: i64, interval_ms: i64) -> Option<i64> {
    (interval_ms > 0).then(|| timestamp_ms.div_euclid(interval_ms) * interval_ms)
}

pub fn canonical_executions(rows: &[Execution]) -> Result<Vec<Execution>, u64> {
    let mut by_id = BTreeMap::<u64, Execution>::new();
    for row in rows.iter().filter(|r| {
        r.crossed && (!r.is_liquidation || r.liquidation_method.as_deref() == Some("market"))
    }) {
        if !row.price.is_finite() || row.price <= 0.0 || !row.size.is_finite() || row.size <= 0.0 {
            continue;
        }
        if let Some(previous) = by_id.get(&row.trade_id) {
            if previous.market != row.market
                || previous.timestamp_ms != row.timestamp_ms
                || previous.price != row.price
                || previous.size != row.size
            {
                return Err(row.trade_id);
            }
        } else {
            by_id.insert(row.trade_id, row.clone());
        }
    }
    let mut result: Vec<_> = by_id.into_values().collect();
    result.sort_by_key(|a| (a.timestamp_ms, a.trade_id));
    Ok(result)
}

pub fn candles(rows: &[Execution], interval_ms: i64) -> Vec<Candle> {
    if interval_ms <= 0 {
        return vec![];
    }
    let mut grouped = BTreeMap::<(String, i64), Vec<&Execution>>::new();
    for row in rows
        .iter()
        .filter(|r| r.price.is_finite() && r.price > 0.0 && r.size.is_finite() && r.size > 0.0)
    {
        if let Some(t) = bucket_start(row.timestamp_ms, interval_ms) {
            grouped
                .entry((row.market.clone(), t))
                .or_default()
                .push(row);
        }
    }
    grouped
        .into_iter()
        .map(|((market, timestamp_ms), mut items)| {
            items.sort_by_key(|r| (r.timestamp_ms, r.trade_id));
            Candle {
                market,
                timestamp_ms,
                open: items.first().unwrap().price,
                high: items
                    .iter()
                    .map(|x| x.price)
                    .fold(f64::NEG_INFINITY, f64::max),
                low: items.iter().map(|x| x.price).fold(f64::INFINITY, f64::min),
                close: items.last().unwrap().price,
                base_volume: items.iter().map(|x| x.size).sum(),
                quote_volume: items.iter().map(|x| x.size * x.price).sum(),
                trade_count: items.len() as u64,
            }
        })
        .collect()
}

pub fn max_drawdown(prices: &[f64]) -> Option<f64> {
    let mut peak = f64::NEG_INFINITY;
    let mut worst = 0.0f64;
    let mut count = 0;
    for &p in prices.iter().filter(|p| p.is_finite() && **p > 0.0) {
        peak = peak.max(p);
        worst = worst.min(p / peak - 1.0);
        count += 1;
    }
    (count > 0).then_some(worst)
}

pub fn log_returns(prices: &[f64]) -> Vec<f64> {
    prices
        .windows(2)
        .filter_map(|w| {
            if w[0].is_finite() && w[1].is_finite() && w[0] > 0.0 && w[1] > 0.0 {
                Some((w[1] / w[0]).ln())
            } else {
                None
            }
        })
        .collect()
}

pub fn realized_volatility(prices: &[f64]) -> Option<f64> {
    let r = log_returns(prices);
    if r.is_empty() {
        return None;
    }
    Some(r.iter().map(|x| x * x).sum::<f64>().sqrt())
}

pub fn recovery_fraction(reference: f64, low: f64, current: f64) -> Option<f64> {
    if !reference.is_finite()
        || !low.is_finite()
        || !current.is_finite()
        || reference <= low
        || low <= 0.0
    {
        return None;
    }
    Some((current - low) / (reference - low))
}

pub fn position_side(direction: &str) -> PositionSide {
    if direction.ends_with("Long") {
        PositionSide::Long
    } else if direction.ends_with("Short") {
        PositionSide::Short
    } else {
        PositionSide::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fill(id: u64, t: i64, p: f64, s: f64, crossed: bool, liq: bool) -> Execution {
        Execution {
            trade_id: id,
            timestamp_ms: t,
            market: "BTC".into(),
            price: p,
            size: s,
            crossed,
            is_liquidation: liq,
            liquidation_method: liq.then(|| "market".into()),
        }
    }
    #[test]
    fn buckets_align_before_and_after_epoch() {
        assert_eq!(bucket_start(61_234, 1_000), Some(61_000));
        assert_eq!(bucket_start(-1, 1_000), Some(-1_000));
        assert_eq!(bucket_start(1, 0), None);
    }
    #[test]
    fn crossed_filter_and_id_pairing_count_once() {
        let rows = [
            fill(1, 10, 100.0, 2.0, true, false),
            fill(1, 10, 100.0, 2.0, true, false),
            fill(2, 20, 99.0, 1.0, false, false),
            fill(3, 30, 90.0, 1.0, true, true),
            Execution {
                trade_id: 4,
                timestamp_ms: 40,
                market: "BTC".into(),
                price: 88.0,
                size: 2.0,
                crossed: false,
                is_liquidation: true,
                liquidation_method: Some("backstop".into()),
            },
        ];
        let out = canonical_executions(&rows).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].trade_id, 1);
        assert_eq!(out[1].trade_id, 3);
    }
    #[test]
    fn identifier_conflicts_are_explicit() {
        let rows = [
            fill(7, 10, 100.0, 1.0, true, false),
            fill(7, 10, 101.0, 1.0, true, false),
        ];
        assert_eq!(canonical_executions(&rows), Err(7));
    }
    #[test]
    fn candle_ohlcv_uses_stable_trade_order() {
        let rows = [
            fill(2, 1_200, 102.0, 1.0, true, false),
            fill(1, 1_100, 100.0, 2.0, true, false),
            fill(3, 2_100, 98.0, 1.0, true, false),
        ];
        let bars = candles(&rows, 1_000);
        assert_eq!(bars.len(), 2);
        assert_eq!(
            (bars[0].open, bars[0].high, bars[0].low, bars[0].close),
            (100.0, 102.0, 100.0, 102.0)
        );
        assert_eq!(bars[0].quote_volume, 302.0);
        assert_eq!(bars[0].trade_count, 2);
    }
    #[test]
    fn missing_candle_buckets_remain_missing() {
        let rows = [
            fill(1, 100, 10.0, 1.0, true, false),
            fill(2, 3_100, 11.0, 1.0, true, false),
        ];
        assert_eq!(candles(&rows, 1_000).len(), 2);
    }
    #[test]
    fn drawdown_and_log_return_calculations() {
        assert!((max_drawdown(&[100.0, 90.0, 110.0, 88.0]).unwrap() + 0.2).abs() < 1e-12);
        assert!((log_returns(&[100.0, 110.0])[0] - (1.1f64).ln()).abs() < 1e-12);
        assert!(realized_volatility(&[100.0, 110.0]).unwrap() > 0.0);
    }
    #[test]
    fn recovery_milestones_are_fractional_and_guarded() {
        assert_eq!(recovery_fraction(100.0, 80.0, 90.0), Some(0.5));
        assert_eq!(recovery_fraction(80.0, 80.0, 90.0), None);
    }
    #[test]
    fn liquidation_position_side_is_not_inferred_from_buy_sell() {
        assert_eq!(position_side("Liquidated Cross Long"), PositionSide::Long);
        assert_eq!(position_side("Close Short"), PositionSide::Short);
        assert_eq!(position_side("Auto-Deleveraging"), PositionSide::Unknown);
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SourceManifest {
    pub source_url: String,
    pub revision: String,
    pub downloaded_at_utc: String,
    pub bytes: u64,
    pub sha256: String,
    pub row_count: Option<u64>,
    pub schema_fingerprint: Option<String>,
    pub observed_timestamp_range: Option<[String; 2]>,
    pub status: String,
}
