//! Route registration and OpenAPI generation share one route catalog.
use crate::*;
use axum::{response::Html, routing::get};
use serde_json::{Value, json};

macro_rules! catalog {
    ($($path:literal => $handler:path),* $(,)?) => {
        pub fn router() -> Router<App> {
            Router::new()$(.route($path, get($handler)))*
                .route("/api/v1/openapi.json", get(spec))
                .route("/api/v1/docs", get(docs))
        }
        const ROUTES: &[&str] = &[$($path),*];
    };
}

catalog! {
    "/api/v1/health" => health,
    "/api/v1/metadata" => metadata,
    "/api/v1/coverage" => analysis_handlers::coverage,
    "/api/v1/events" => analysis_handlers::events,
    "/api/v1/events/phases" => analysis_handlers::phases,
    "/api/v1/analysis/event-detection" => event_detection::detection,
    "/api/v1/events/annotations" => analysis_handlers::annotations,
    "/api/v1/overview" => overview,
    "/api/v1/overview/dashboard" => overview_dashboard::dashboard,
    "/api/v1/overview/series" => overview_dashboard::series,
    "/api/v1/analysis/correlation" => analysis_handlers::correlation,
    "/api/v1/analysis/lead-lag" => analysis_handlers::lead_lag,
    "/api/v1/analysis/drawdown" => analysis_handlers::drawdown,
    "/api/v1/analysis/recovery" => analysis_handlers::recovery,
    "/api/v1/analysis/synchronization" => analysis_handlers::synchronization,
    "/api/v1/markets" => markets,
    "/api/v1/markets/{market}" => market_handlers::detail,
    "/api/v1/markets/{market}/investigation" => market_research::investigation,
    "/api/v1/markets/{market}/candles" => market_handlers::candles,
    "/api/v1/markets/{market}/metrics" => market_handlers::metrics,
    "/api/v1/markets/{market}/trades" => market_handlers::trades,
    "/api/v1/markets/{market}/liquidations" => market_handlers::liquidations,
    "/api/v1/replay/workspace/manifest" => replay_workspace::manifest,
    "/api/v1/replay/workspace/chunk" => replay_workspace::chunk,
    "/api/v1/replay/manifest" => replay_handlers::manifest,
    "/api/v1/replay/chunk" => replay_handlers::chunk,
    "/api/v1/research/findings" => analysis_handlers::findings,
    "/api/v1/accounts" => accounts,
    "/api/v1/accounts/{address}" => handlers::account_detail,
    "/api/v1/accounts/{address}/activity" => handlers::account_activity,
    "/api/v1/trades" => trade_handlers::trades,
    "/api/v1/trades/distribution" => trade_handlers::distribution,
    "/api/v1/trades/flow" => trade_handlers::flow,
    "/api/v1/trades/large" => trade_handlers::large,
    "/api/v1/liquidations" => handlers::liquidations,
    "/api/v1/liquidations/summary" => handlers::liquidation_summary,
    "/api/v1/liquidations/timeline" => handlers::liquidation_timeline,
    "/api/v1/liquidations/distribution" => handlers::liquidation_distribution,
    "/api/v1/liquidations/markets" => handlers::liquidation_markets,
    "/api/v1/liquidations/heatmap" => handlers::liquidation_heatmap,
    "/api/v1/liquidations/impact" => handlers::liquidation_impact,
    "/api/v1/data/quality" => quality,
    "/api/v1/data/manifests" => analysis_handlers::manifests,
}

fn query_names(path: &str) -> Vec<&'static str> {
    let window = ["from_ms", "to_ms"];
    let trade = [
        "market",
        "from_ms",
        "to_ms",
        "side",
        "min_notional",
        "max_notional",
        "limit",
        "offset",
        "cursor",
    ];
    let liq = [
        "market",
        "from_ms",
        "to_ms",
        "side",
        "method",
        "min_notional",
        "max_notional",
        "account",
        "limit",
        "cursor",
    ];
    let mut names = match path {
        "/api/v1/trades" => trade.to_vec(),
        "/api/v1/trades/large" => {
            [trade.as_slice(), &["threshold_mode", "threshold_value"]].concat()
        }
        "/api/v1/trades/distribution" | "/api/v1/trades/flow" => trade[..6].to_vec(),
        "/api/v1/liquidations" => liq.to_vec(),
        p if p.starts_with("/api/v1/liquidations/") => liq[..8].to_vec(),
        "/api/v1/markets" => vec!["limit", "sort"],
        "/api/v1/markets/{market}/candles" => {
            vec!["from_ms", "to_ms", "interval", "limit", "offset", "cursor"]
        }
        "/api/v1/markets/{market}/trades" => trade[1..].to_vec(),
        "/api/v1/markets/{market}/liquidations" => vec![
            "from_ms",
            "to_ms",
            "side",
            "method",
            "min_notional",
            "max_notional",
            "limit",
            "offset",
            "cursor",
        ],
        "/api/v1/markets/{market}/metrics" => window.to_vec(),
        "/api/v1/accounts" => vec!["prefix", "sort", "order", "limit", "offset", "cursor"],
        "/api/v1/accounts/{address}/activity" => vec!["limit", "offset", "cursor"],
        "/api/v1/replay/chunk" => vec![
            "stream", "from_ms", "to_ms", "market", "format", "limit", "offset", "cursor",
        ],
        "/api/v1/replay/workspace/chunk" => vec!["from_ms"],
        "/api/v1/overview/series" => vec!["market"],
        "/api/v1/analysis/correlation" => vec!["from_ms", "to_ms", "markets", "interval", "method"],
        "/api/v1/analysis/lead-lag" => vec![
            "from_ms",
            "to_ms",
            "market",
            "other_market",
            "interval",
            "method",
            "max_lag",
        ],
        "/api/v1/analysis/synchronization" => vec!["from_ms", "to_ms", "interval", "threshold_pct"],
        "/api/v1/analysis/event-detection" => vec![
            "mode",
            "from_ms",
            "to_ms",
            "as_of_ms",
            "market",
            "lookback",
            "min_history",
            "return_z",
            "volume_z",
            "liquidation_z",
            "sync_drawdown_pct",
            "sync_fraction",
            "change_point_threshold",
            "change_point_drift",
            "sell_share",
            "sell_share_change",
            "stabilization_bars",
            "stabilization_return",
            "recovery_fraction",
        ],
        "/api/v1/analysis/drawdown"
        | "/api/v1/analysis/recovery"
        | "/api/v1/events/annotations" => vec!["from_ms", "to_ms", "market", "limit"],
        _ => Vec::new(),
    };
    names.dedup();
    names
}

fn parameter(name: &str, location: &str, required: bool) -> Value {
    let kind = match name {
        "from_ms" | "to_ms" | "as_of_ms" | "limit" | "offset" | "max_lag" | "lookback"
        | "min_history" | "stabilization_bars" => "integer",
        "min_notional"
        | "max_notional"
        | "threshold_value"
        | "threshold_pct"
        | "return_z"
        | "volume_z"
        | "liquidation_z"
        | "sync_drawdown_pct"
        | "sync_fraction"
        | "change_point_threshold"
        | "change_point_drift"
        | "sell_share"
        | "sell_share_change"
        | "stabilization_return"
        | "recovery_fraction" => "number",
        _ => "string",
    };
    let mut schema = json!({"type":kind});
    if name == "limit" {
        schema["minimum"] = json!(1);
        schema["maximum"] = json!(10000);
    }
    let description = match name {
        "from_ms" => "Inclusive UTC epoch millisecond boundary.",
        "to_ms" => "Exclusive UTC epoch millisecond boundary.",
        "cursor" => {
            "Opaque nextCursor from the preceding page with identical filters. Cannot be combined with a nonzero offset."
        }
        "offset" => "Legacy offset. Prefer cursor pagination where available.",
        _ => "Endpoint filter or selection.",
    };
    json!({"name":name,"in":location,"required":required,"description":description,"schema":schema})
}

pub fn document() -> Value {
    let mut paths = serde_json::Map::new();
    for path in ROUTES {
        let mut params = Vec::new();
        for name in ["market", "address"] {
            if path.contains(&format!("{{{name}}}")) {
                params.push(parameter(name, "path", true));
            }
        }
        for name in query_names(path) {
            let required = matches!(
                (*path, name),
                ("/api/v1/replay/chunk", "stream" | "from_ms" | "to_ms")
                    | ("/api/v1/replay/workspace/chunk", "from_ms")
                    | ("/api/v1/overview/series", "market")
                    | ("/api/v1/trades/large", "threshold_mode" | "threshold_value")
                    | ("/api/v1/analysis/lead-lag", "market" | "other_market")
            );
            params.push(parameter(name, "query", required));
        }
        let summary = path
            .trim_start_matches("/api/v1/")
            .replace(['/', '{', '}', '-'], " ");
        let response_schema = match *path {
            "/api/v1/trades" | "/api/v1/trades/large" | "/api/v1/markets/{market}/trades" => {
                "TradePage"
            }
            "/api/v1/liquidations" | "/api/v1/markets/{market}/liquidations" => "LiquidationPage",
            "/api/v1/replay/chunk" => "ReplayPage",
            _ => "AnalyticalResponse",
        };
        paths.insert((*path).to_string(), json!({"get":{
            "operationId":path.trim_start_matches("/api/v1/").replace(['/', '{', '}', '-'], "_"),
            "summary":summary,"parameters":params,
            "responses":{
                "200":{"description":"Observed analytical response","content":{"application/json":{"schema":{"$ref":format!("#/components/schemas/{response_schema}")}}}},
                "400":{"description":"Invalid request or cursor","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Error"}}}},
                "503":{"description":"Data unavailable","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Error"}}}},
                "504":{"description":"Query timeout","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Error"}}}}
            }
        }}));
    }
    let mut schemas = crate::schemas::schemas();
    schemas["AnalyticalResponse"] = json!({"type":"object","additionalProperties":true,"properties":{
        "data":{"type":"array","items":{}},"units":{"type":"object","additionalProperties":true},
        "coverage":{"type":["object","string"]},"provenance":{"type":"string"},
        "hasMore":{"type":"boolean"},"nextCursor":{"type":["string","null"]}}});
    if let Some(operation) = paths.get_mut("/api/v1/replay/chunk") {
        operation["get"]["responses"]["200"]["content"]["application/vnd.apache.arrow.stream"] =
            json!({"schema":{"type":"string","format":"binary"}});
    }
    json!({"openapi":"3.1.0","info":{"title":"Crash Reconstruction API","version":"1.0.0",
    "description":"Read-only historical execution and liquidation analysis. Times are UTC. Notionals are quote-asset proxies."},
    "paths":paths,"components":{"schemas":schemas}})
}

async fn spec() -> Json<Value> {
    Json(document())
}

async fn docs() -> Html<&'static str> {
    Html(
        r#"<!doctype html><html lang="en"><meta charset="utf-8"><title>Crash Reconstruction API</title>
    <style>body{font:16px system-ui;max-width:900px;margin:2rem auto;padding:0 1rem}select,input,button{font:inherit;padding:.5rem}label{display:block;margin:.7rem 0}pre{white-space:pre-wrap;overflow-wrap:anywhere;background:#eee;padding:1rem}</style>
    <h1>Crash Reconstruction API</h1><p><a href="/api/v1/openapi.json">OpenAPI document</a></p>
    <label>Endpoint <select id="path"></select></label><form id="form"><div id="params"></div><button>Send GET request</button></form>
    <pre id="result" aria-live="polite">Loading endpoints…</pre>
    <script>
    const pathSelect=document.getElementById('path'), fields=document.getElementById('params'), result=document.getElementById('result');
    let spec;
    function show(){fields.replaceChildren();for(const p of spec.paths[pathSelect.value].get.parameters){const label=document.createElement('label');label.textContent=p.name+' ('+p.in+') ';const input=document.createElement('input');input.name=p.name;input.required=p.required;label.append(input);fields.append(label)}result.textContent='Ready.'}
    fetch('/api/v1/openapi.json').then(r=>r.json()).then(s=>{spec=s;for(const p of Object.keys(s.paths)){const o=document.createElement('option');o.value=p;o.textContent=p;pathSelect.append(o)}show()}).catch(e=>result.textContent=String(e));
    pathSelect.onchange=show;
    document.getElementById('form').onsubmit=async e=>{e.preventDefault();let path=pathSelect.value;const q=new URLSearchParams();for(const p of spec.paths[path].get.parameters){const v=fields.querySelector('[name="'+p.name+'"]').value;if(p.in==='path')path=path.replace('{'+p.name+'}',encodeURIComponent(v));else if(v)q.set(p.name,v)}try{const r=await fetch(path+'?'+q);result.textContent=r.status+' '+r.statusText+'\n'+await r.text()}catch(e){result.textContent=String(e)}};
    </script></html>"#,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_references_and_pagination_parameters_are_valid() {
        fn check_refs(document: &Value, value: &Value) {
            match value {
                Value::Object(object) => {
                    if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
                        assert!(
                            document
                                .pointer(reference.strip_prefix('#').unwrap())
                                .is_some(),
                            "{reference}"
                        );
                    }
                    for child in object.values() {
                        check_refs(document, child);
                    }
                }
                Value::Array(array) => {
                    for child in array {
                        check_refs(document, child);
                    }
                }
                _ => {}
            }
        }
        let doc = document();
        check_refs(&doc, &doc);
        for path in [
            "/api/v1/trades",
            "/api/v1/accounts",
            "/api/v1/markets/{market}/candles",
            "/api/v1/replay/chunk",
        ] {
            assert!(
                doc["paths"][path]["get"]["parameters"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|parameter| parameter["name"] == "cursor")
            );
        }
    }
}
