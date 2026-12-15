//! Shared wire types for paginated analytical records and API errors.
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TradeRecord {
    pub timestamp: String,
    pub market: String,
    pub side: Option<String>,
    pub price: f64,
    pub size: f64,
    pub notional: f64,
    pub trade_id: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LiquidationRecord {
    pub timestamp: String,
    pub market: String,
    pub account: String,
    pub direction: String,
    pub method: Option<String>,
    pub price: f64,
    pub size: f64,
    pub notional: f64,
    pub realized_pnl: Option<f64>,
    pub trade_id: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReplayRecord {
    pub timestamp_ms: i64,
    pub market: String,
    pub trade_id: String,
    pub account: Option<String>,
    pub side: Option<String>,
    pub direction: Option<String>,
    pub method: Option<String>,
    pub price: f64,
    pub size: f64,
    pub notional: f64,
}

#[derive(JsonSchema)]
#[allow(dead_code)]
#[serde(rename_all = "camelCase")]
pub struct CursorPage<T> {
    pub data: Vec<T>,
    pub count: usize,
    pub limit: usize,
    pub has_more: bool,
    pub next_cursor: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct ErrorBody {
    pub error: String,
    pub code: String,
    pub status: u16,
    pub message: String,
}

pub fn schemas() -> Value {
    let mut result = serde_json::Map::new();
    for (name, schema) in [
        (
            "TradePage",
            serde_json::to_value(schemars::schema_for!(CursorPage<TradeRecord>)).unwrap(),
        ),
        (
            "LiquidationPage",
            serde_json::to_value(schemars::schema_for!(CursorPage<LiquidationRecord>)).unwrap(),
        ),
        (
            "ReplayPage",
            serde_json::to_value(schemars::schema_for!(CursorPage<ReplayRecord>)).unwrap(),
        ),
        (
            "Error",
            serde_json::to_value(schemars::schema_for!(ErrorBody)).unwrap(),
        ),
    ] {
        let mut schema = schema;
        if let Some(definitions) = schema
            .as_object_mut()
            .and_then(|o| o.remove("$defs"))
            .and_then(|v| v.as_object().cloned())
        {
            for (key, value) in definitions {
                result.insert(key, rewrite(value));
            }
        }
        if let Some(object) = schema.as_object_mut() {
            object.remove("$schema");
        }
        result.insert(name.into(), rewrite(schema));
    }
    Value::Object(result)
}

fn rewrite(mut value: Value) -> Value {
    match &mut value {
        Value::Object(map) => {
            for (key, child) in map {
                if key == "$ref" {
                    if let Some(reference) = child.as_str() {
                        *child =
                            Value::String(reference.replace("#/$defs/", "#/components/schemas/"));
                    }
                } else {
                    *child = rewrite(child.take());
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                *child = rewrite(child.take());
            }
        }
        _ => {}
    }
    value
}
