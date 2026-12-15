//! Read observed candle series and calculate matched return statistics.
use duckdb::{params_from_iter, types::Value as Db};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone)]
pub struct Bar {
    pub market: String,
    pub timestamp_ms: i64,
    pub close: f64,
    pub high: f64,
    pub low: f64,
}

pub fn bars(
    c: &duckdb::Connection,
    table: &str,
    from: i64,
    to: i64,
    market: Option<&str>,
) -> duckdb::Result<Vec<Bar>> {
    if !matches!(table, "5m" | "15m" | "30m" | "1h") {
        return Err(duckdb::Error::InvalidParameterName(
            "unsupported candle interval".into(),
        ));
    }
    if table == "30m" {
        let mut sql = "SELECT coin,bucket_ms,last(close ORDER BY timestamp_ms),max(high),min(low) FROM (SELECT coin,timestamp_ms,close,high,low,timestamp_ms-timestamp_ms%1800000 AS bucket_ms FROM candles_5m WHERE timestamp_ms>=? AND timestamp_ms<?".to_string();
        let source_from = from.saturating_sub(from.rem_euclid(1_800_000));
        let source_to = to.saturating_add(1_799_999);
        let mut p = vec![Db::BigInt(source_from), Db::BigInt(source_to)];
        if let Some(m) = market {
            sql.push_str(" AND coin=?");
            p.push(Db::Text(m.to_string()));
        }
        sql.push_str(
            ") GROUP BY coin,bucket_ms HAVING bucket_ms>=? AND bucket_ms<? ORDER BY coin,bucket_ms",
        );
        p.push(Db::BigInt(from));
        p.push(Db::BigInt(to));
        let mut q = c.prepare(&sql)?;
        let mut rows = q.query(params_from_iter(p))?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(Bar {
                market: r.get(0)?,
                timestamp_ms: r.get(1)?,
                close: r.get(2)?,
                high: r.get(3)?,
                low: r.get(4)?,
            });
        }
        return Ok(out);
    }
    let sql = if market.is_some() {
        format!(
            "SELECT coin,timestamp_ms,close,high,low FROM candles_{table} WHERE timestamp_ms>=? AND timestamp_ms<? AND coin=? ORDER BY coin,timestamp_ms"
        )
    } else {
        format!(
            "SELECT coin,timestamp_ms,close,high,low FROM candles_{table} WHERE timestamp_ms>=? AND timestamp_ms<? ORDER BY coin,timestamp_ms"
        )
    };
    let mut p = vec![Db::BigInt(from), Db::BigInt(to)];
    if let Some(m) = market {
        p.push(Db::Text(m.to_string()));
    }
    let mut q = c.prepare(&sql)?;
    let mut rows = q.query(params_from_iter(p))?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        out.push(Bar {
            market: r.get(0)?,
            timestamp_ms: r.get(1)?,
            close: r.get(2)?,
            high: r.get(3)?,
            low: r.get(4)?,
        });
    }
    Ok(out)
}
pub fn market_names(
    c: &duckdb::Connection,
    requested: Option<&str>,
    limit: usize,
) -> duckdb::Result<Vec<String>> {
    if let Some(requested) = requested {
        let mut names: Vec<String> = requested
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        names.sort();
        names.dedup();
        return Ok(names.into_iter().take(limit).collect());
    }
    let mut statement = c.prepare("SELECT coin FROM market_executions GROUP BY coin ORDER BY sum(abs(price*size)) DESC,coin LIMIT ?")?;
    let mut rows = statement.query([limit as i64])?;
    let mut names = Vec::new();
    while let Some(row) = rows.next()? {
        names.push(row.get::<_, String>(0)?);
    }
    Ok(names)
}
pub fn by_market(bars: &[Bar]) -> HashMap<String, Vec<Bar>> {
    let mut map = HashMap::new();
    for bar in bars {
        map.entry(bar.market.clone())
            .or_insert_with(Vec::new)
            .push(bar.clone());
    }
    map
}
pub fn returns(bars: &[Bar], width: i64) -> BTreeMap<i64, f64> {
    let mut out = BTreeMap::new();
    for w in bars.windows(2) {
        if w[1].timestamp_ms - w[0].timestamp_ms == width && w[0].close > 0.0 && w[1].close > 0.0 {
            out.insert(w[1].timestamp_ms + width, (w[1].close / w[0].close).ln());
        }
    }
    out
}
fn ranks(values: &[f64]) -> Vec<f64> {
    let mut order: Vec<(usize, f64)> = values.iter().copied().enumerate().collect();
    order.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    let mut out = vec![0.0; values.len()];
    let mut i = 0;
    while i < order.len() {
        let mut j = i + 1;
        while j < order.len() && order[j].1 == order[i].1 {
            j += 1;
        }
        let rank = ((i + 1 + j) as f64) / 2.0;
        for k in i..j {
            out[order[k].0] = rank;
        }
        i = j;
    }
    out
}
pub fn correlation_coefficient(x: &[f64], y: &[f64], spearman: bool) -> Option<f64> {
    if x.len() < 2 || x.len() != y.len() {
        return None;
    }
    let (x, y) = if spearman {
        (ranks(x), ranks(y))
    } else {
        (x.to_vec(), y.to_vec())
    };
    let mx = x.iter().sum::<f64>() / x.len() as f64;
    let my = y.iter().sum::<f64>() / y.len() as f64;
    let mut covariance = 0.0;
    let mut vx = 0.0;
    let mut vy = 0.0;
    for (a, b) in x.iter().zip(&y) {
        let dx = a - mx;
        let dy = b - my;
        covariance += dx * dy;
        vx += dx * dx;
        vy += dy * dy;
    }
    let d = (vx * vy).sqrt();
    (d > 0.0).then_some(covariance / d)
}
