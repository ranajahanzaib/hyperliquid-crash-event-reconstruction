//! Bounded point-in-time data delivery for the replay client.
use crate::{
    App, connect, data_error,
    pagination::{self, Page},
};
use arrow::{
    array::{ArrayRef, Float64Array, Int64Array, StringArray},
    datatypes::{DataType, Field, Schema},
    ipc::writer::StreamWriter,
    record_batch::RecordBatch,
};
use axum::{
    Json,
    body::Body,
    extract::{Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use duckdb::{Row, params_from_iter, types::Value as Db};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

const MAX_CHUNK_MS: i64 = 300_000;
const MAX_LIMIT: usize = 10_000;
const MAX_OFFSET: usize = 1_000_000;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Stream {
    Executions,
    Liquidations,
}

impl Stream {
    fn as_str(self) -> &'static str {
        match self {
            Self::Executions => "executions",
            Self::Liquidations => "liquidations",
        }
    }

    fn table(self) -> &'static str {
        match self {
            Self::Executions => "market_executions",
            Self::Liquidations => "liquidation_fills",
        }
    }
}

#[derive(Deserialize)]
pub struct ChunkQuery {
    stream: Stream,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    market: Option<String>,
    format: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
    cursor: Option<String>,
}

struct ReplayRow {
    timestamp_ms: i64,
    market: String,
    trade_id: String,
    address: Option<String>,
    side: Option<String>,
    direction: Option<String>,
    method: Option<String>,
    price: f64,
    size: f64,
    notional: f64,
    cursor: String,
}

#[derive(Clone, Copy)]
struct Bounds {
    from: i64,
    to: i64,
    limit: usize,
    offset: usize,
}

fn bad(message: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({"error": message}))).into_response()
}

fn valid_market(market: &str) -> bool {
    !market.is_empty()
        && market.len() <= 64
        && market
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ":-_/@.".contains(c))
}

fn stream_rows(
    connection: &duckdb::Connection,
    query: &ChunkQuery,
    bounds: Bounds,
    page: &Page,
    cursor_clause: &str,
    cursor_params: Vec<Db>,
) -> duckdb::Result<Vec<ReplayRow>> {
    let projection = match query.stream {
        Stream::Executions => {
            "epoch_ms(timestamp)::BIGINT,coin,trade_id::VARCHAR,CAST(NULL AS VARCHAR),side,CAST(NULL AS VARCHAR),CAST(NULL AS VARCHAR),price,size,abs(price*size)"
        }
        Stream::Liquidations => {
            "epoch_ms(timestamp)::BIGINT,coin,trade_id::VARCHAR,address,CAST(NULL AS VARCHAR),direction,liquidation_method,price,size,abs(price*size)"
        }
    };
    let mut sql = format!(
        "SELECT {projection},{} FROM {} WHERE epoch_ms(timestamp)>=? AND epoch_ms(timestamp)<?",
        pagination::PROJECTION,
        query.stream.table()
    );
    let mut params = vec![Db::BigInt(bounds.from), Db::BigInt(bounds.to)];
    if let Some(market) = &query.market {
        sql.push_str(" AND coin=?");
        params.push(Db::Text(market.clone()));
    }
    sql.push_str(cursor_clause);
    params.extend(cursor_params);
    sql.push_str(&format!(" ORDER BY {} LIMIT ? OFFSET ?", pagination::ORDER));
    params.extend([
        Db::BigInt((bounds.limit + 1) as i64),
        Db::BigInt(bounds.offset as i64),
    ]);
    let mut statement = connection.prepare(&sql)?;
    let mut result = statement.query(params_from_iter(params))?;
    let mut rows = Vec::new();
    while let Some(row) = result.next()? {
        let mut item = map_row(row)?;
        item.cursor = page.token(row, 10, None)?;
        rows.push(item);
    }
    Ok(rows)
}

fn map_row(row: &Row) -> duckdb::Result<ReplayRow> {
    Ok(ReplayRow {
        timestamp_ms: row.get(0)?,
        market: row.get(1)?,
        trade_id: row.get(2)?,
        address: row.get(3)?,
        side: row.get(4)?,
        direction: row.get(5)?,
        method: row.get(6)?,
        price: row.get(7)?,
        size: row.get(8)?,
        notional: row.get(9)?,
        cursor: String::new(),
    })
}

fn stream_summary(connection: &duckdb::Connection, stream: Stream) -> duckdb::Result<Value> {
    let mut statement = connection.prepare(&format!(
        "SELECT count(*),min(epoch_ms(timestamp)),max(epoch_ms(timestamp)),count(DISTINCT coin) FROM {}",
        stream.table()
    ))?;
    let mut rows = statement.query([])?;
    let row = rows.next()?.expect("aggregate query returns one row");
    Ok(json!({
        "rows": row.get::<_, i64>(0)?,
        "firstTimestampMs": row.get::<_, Option<i64>>(1)?,
        "lastTimestampMs": row.get::<_, Option<i64>>(2)?,
        "markets": row.get::<_, i64>(3)?
    }))
}

pub async fn manifest(State(state): State<App>) -> Response {
    let _permit = state.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Value> {
        let connection = connect(&state)?;
        Ok(json!({
            "eventWindow": {"fromMs": 1760054400000_i64, "toMs": 1760140800000_i64, "toExclusive": true},
            "streams": {
                "executions": stream_summary(&connection, Stream::Executions)?,
                "liquidations": stream_summary(&connection, Stream::Liquidations)?
            },
            "limits": {"maxChunkMs": MAX_CHUNK_MS, "maxPageSize": MAX_LIMIT, "maxOffset": MAX_OFFSET},
            "formats": ["json", "arrow"],
            "coverage": "Observed October 10, 2025 source records only; this does not imply order-book or mark-price coverage.",
            "provenance": "Locally processed Hyperliquid Reservoir execution and liquidation datasets."
        }))
    })();
    match result {
        Ok(value) => Json(value).into_response(),
        Err(error) => data_error(error).into_response(),
    }
}

pub async fn chunk(State(state): State<App>, Query(query): Query<ChunkQuery>) -> Response {
    let (Some(from_ms), Some(to_ms)) = (query.from_ms, query.to_ms) else {
        return bad("from_ms and to_ms are required");
    };
    if from_ms >= to_ms {
        return bad("from_ms must be earlier than to_ms");
    }
    if to_ms.saturating_sub(from_ms) > MAX_CHUNK_MS {
        return bad("time range exceeds the 300000 ms maximum chunk duration");
    }
    if let Some(market) = query.market.as_deref()
        && !valid_market(market)
    {
        return bad("market contains unsupported characters");
    }
    let format = query.format.as_deref().unwrap_or("json");
    if !["json", "arrow"].contains(&format) {
        return bad("format must be json or arrow");
    }
    let limit = query.limit.unwrap_or(5_000).clamp(1, MAX_LIMIT);
    let offset = query.offset.unwrap_or(0);
    if offset > MAX_OFFSET {
        return bad("offset exceeds the supported maximum");
    }
    let mut cursor_params = Vec::new();
    let bounds = Bounds {
        from: from_ms,
        to: to_ms,
        limit,
        offset,
    };
    let scope = format!("{from_ms}:{to_ms}:{:?}", query.market);
    let (page, cursor_clause) = match Page::new(
        query.stream.as_str(),
        &scope,
        &[],
        query.cursor.as_deref(),
        offset,
        &mut cursor_params,
    ) {
        Ok(value) => value,
        Err(error) => return error,
    };

    let _permit = state.permits.acquire().await.unwrap();
    let result = (|| -> duckdb::Result<Vec<ReplayRow>> {
        let connection = connect(&state)?;
        stream_rows(
            &connection,
            &query,
            bounds,
            &page,
            &cursor_clause,
            cursor_params,
        )
    })();
    match result {
        Ok(mut rows) => {
            let has_more = rows.len() > limit;
            rows.truncate(limit);
            let next_cursor = if has_more {
                rows.last().map(|row| row.cursor.clone())
            } else {
                None
            };
            if format == "arrow" {
                match arrow_response(rows, query.stream, bounds, has_more, next_cursor) {
                    Ok(response) => response,
                    Err(error) => data_error(error).into_response(),
                }
            } else {
                let data: Vec<Value> = rows.iter().map(json_row).collect();
                Json(json!({
                    "stream": query.stream.as_str(), "fromMs": from_ms, "toMs": to_ms,
                    "data": data, "count": data.len(), "limit": limit, "offset": offset,
                    "hasMore": has_more,
                    "nextCursor": next_cursor,
                    "nextOffset": if has_more { Some(offset + data.len()) } else { None },
                    "coverage": {"fromMs": from_ms, "toMs": to_ms, "toExclusive": true, "historicalOrderbook": false},
                    "units": {"notional": "absolute price × size quote-asset proxy", "timestamp": "UTC epoch milliseconds"},
                    "provenance": "Canonical observed execution or liquidation fills within the requested half-open time window."
                })).into_response()
            }
        }
        Err(error) => data_error(error).into_response(),
    }
}

fn json_row(row: &ReplayRow) -> Value {
    json!(crate::schemas::ReplayRecord {
        timestamp_ms: row.timestamp_ms,
        market: row.market.clone(),
        trade_id: row.trade_id.clone(),
        account: row.address.clone(),
        side: row.side.clone(),
        direction: row.direction.clone(),
        method: row.method.clone(),
        price: row.price,
        size: row.size,
        notional: row.notional,
    })
}

fn arrow_response(
    rows: Vec<ReplayRow>,
    stream: Stream,
    bounds: Bounds,
    has_more: bool,
    next_cursor: Option<String>,
) -> std::result::Result<Response, Box<dyn std::error::Error + Send + Sync>> {
    let Bounds {
        from: from_ms,
        to: to_ms,
        limit,
        offset,
    } = bounds;
    let schema = Arc::new(Schema::new(vec![
        Field::new("timestamp_ms", DataType::Int64, false),
        Field::new("market", DataType::Utf8, false),
        Field::new("trade_id", DataType::Utf8, false),
        Field::new("account", DataType::Utf8, true),
        Field::new("side", DataType::Utf8, true),
        Field::new("direction", DataType::Utf8, true),
        Field::new("method", DataType::Utf8, true),
        Field::new("price", DataType::Float64, false),
        Field::new("size", DataType::Float64, false),
        Field::new("notional", DataType::Float64, false),
    ]));
    let strings = |extract: fn(&ReplayRow) -> Option<&str>| {
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| extract(row).map(str::to_owned))
                .collect::<Vec<_>>(),
        )) as ArrayRef
    };
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(Int64Array::from(
            rows.iter().map(|row| row.timestamp_ms).collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.market.clone())
                .collect::<Vec<_>>(),
        )),
        Arc::new(StringArray::from(
            rows.iter()
                .map(|row| row.trade_id.clone())
                .collect::<Vec<_>>(),
        )),
        strings(|row| row.address.as_deref()),
        strings(|row| row.side.as_deref()),
        strings(|row| row.direction.as_deref()),
        strings(|row| row.method.as_deref()),
        Arc::new(Float64Array::from(
            rows.iter().map(|row| row.price).collect::<Vec<_>>(),
        )),
        Arc::new(Float64Array::from(
            rows.iter().map(|row| row.size).collect::<Vec<_>>(),
        )),
        Arc::new(Float64Array::from(
            rows.iter().map(|row| row.notional).collect::<Vec<_>>(),
        )),
    ];
    let batch = RecordBatch::try_new(schema.clone(), arrays)?;
    let mut bytes = Vec::new();
    {
        let mut writer = StreamWriter::try_new(&mut bytes, &schema)?;
        writer.write(&batch)?;
        writer.finish()?;
    }
    let next_offset = if has_more {
        (offset + batch.num_rows()).to_string()
    } else {
        String::new()
    };
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/vnd.apache.arrow.stream"),
    );
    response
        .headers_mut()
        .insert("x-replay-stream", HeaderValue::from_static(stream.as_str()));
    response
        .headers_mut()
        .insert("x-replay-from-ms", HeaderValue::from(from_ms));
    response
        .headers_mut()
        .insert("x-replay-to-ms", HeaderValue::from(to_ms));
    response
        .headers_mut()
        .insert("x-replay-limit", HeaderValue::from(limit as u64));
    response
        .headers_mut()
        .insert("x-replay-offset", HeaderValue::from(offset as u64));
    response.headers_mut().insert(
        "x-replay-has-more",
        HeaderValue::from_static(if has_more { "true" } else { "false" }),
    );
    response.headers_mut().insert(
        "x-replay-coverage",
        HeaderValue::from_static("observed fills only; historical order-book data unavailable"),
    );
    response.headers_mut().insert(
        "x-replay-units",
        HeaderValue::from_static(
            "timestamp_ms=UTC epoch ms; notional=absolute price x size USDC proxy",
        ),
    );
    response.headers_mut().insert(
        "x-replay-provenance",
        HeaderValue::from_static("canonical observed execution or liquidation fills"),
    );
    if !next_offset.is_empty() {
        response
            .headers_mut()
            .insert("x-replay-next-offset", HeaderValue::from_str(&next_offset)?);
    }
    if let Some(cursor) = next_cursor {
        response
            .headers_mut()
            .insert("x-replay-next-cursor", HeaderValue::from_str(&cursor)?);
    }
    Ok(response)
}
