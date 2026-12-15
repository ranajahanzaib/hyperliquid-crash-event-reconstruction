//! Opaque, filter-bound keyset cursors for chronological records.
use axum::{http::StatusCode, response::Response};
use duckdb::{Row, types::Value as Db};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::hash::{DefaultHasher, Hash, Hasher};

#[derive(Serialize, Deserialize)]
struct Token {
    version: u8,
    scope: u64,
    key: (i64, String, String, String, i64),
    rank: Option<f64>,
}

pub struct Page {
    scope: u64,
}
fn encode(token: &Token) -> String {
    serde_json::to_vec(token)
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn decode(value: &str) -> Option<Token> {
    decode_as(value)
}
fn decode_as<T: serde::de::DeserializeOwned>(value: &str) -> Option<T> {
    if value.len() > 2048 || !value.len().is_multiple_of(2) {
        return None;
    }
    let bytes = value
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let s = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(s, 16).ok()
        })
        .collect::<Option<Vec<_>>>()?;
    serde_json::from_slice(&bytes).ok()
}

#[derive(Serialize, Deserialize)]
struct AccountToken {
    version: u8,
    scope: u64,
    value: f64,
    address: String,
}

pub struct AccountPage {
    page: Page,
}

pub struct TimePage {
    page: Page,
}
impl TimePage {
    pub fn new(
        scope: &str,
        cursor: Option<&str>,
        offset: usize,
    ) -> Result<(Self, String, Vec<Db>), Response> {
        let mut hash = DefaultHasher::new();
        scope.hash(&mut hash);
        let scope = hash.finish();
        let mut clause = String::new();
        let mut params = Vec::new();
        if let Some(cursor) = cursor {
            let invalid = || {
                crate::contract::error_response(
                    StatusCode::BAD_REQUEST,
                    "invalid_cursor",
                    "Cursor is invalid or belongs to another query.",
                )
            };
            if offset != 0 {
                return Err(invalid());
            }
            let token = decode(cursor)
                .filter(|t| t.version == 1 && t.scope == scope && t.rank.is_none())
                .ok_or_else(invalid)?;
            clause = " AND timestamp_ms > ?".into();
            params.push(Db::BigInt(token.key.0));
        }
        Ok((
            Self {
                page: Page { scope },
            },
            clause,
            params,
        ))
    }
    pub fn mark(&self, row: &Row, mut value: Value) -> duckdb::Result<Value> {
        let token = Token {
            version: 1,
            scope: self.page.scope,
            key: (row.get(0)?, String::new(), String::new(), String::new(), 0),
            rank: None,
        };
        value["_cursor"] = json!(encode(&token));
        Ok(value)
    }
    pub fn finish(&self, data: &mut Vec<Value>, limit: usize) -> (bool, Option<String>) {
        self.page.finish(data, limit)
    }
}
impl AccountPage {
    pub fn new(
        scope: &str,
        cursor: Option<&str>,
        offset: usize,
        sort: &str,
        ascending: bool,
    ) -> Result<(Self, String, Vec<Db>), Response> {
        let mut hash = DefaultHasher::new();
        scope.hash(&mut hash);
        let scope = hash.finish();
        let invalid = || {
            crate::contract::error_response(
                StatusCode::BAD_REQUEST,
                "invalid_cursor",
                "Cursor is invalid or belongs to another query.",
            )
        };
        let mut clause = String::new();
        let mut params = Vec::new();
        if let Some(cursor) = cursor {
            if offset != 0 {
                return Err(invalid());
            }
            let token: AccountToken = decode_as(cursor)
                .filter(|t: &AccountToken| {
                    t.version == 1 && t.scope == scope && t.value.is_finite()
                })
                .ok_or_else(invalid)?;
            let op = if ascending { ">" } else { "<" };
            if sort == "a.address" {
                clause = format!(" AND a.address {op} ?");
                params.push(Db::Text(token.address));
            } else {
                clause = format!(
                    " AND (coalesce({sort},0) {op} ? OR (coalesce({sort},0) = ? AND a.address > ?))"
                );
                params.extend([
                    Db::Double(token.value),
                    Db::Double(token.value),
                    Db::Text(token.address),
                ]);
            }
        }
        Ok((
            Self {
                page: Page { scope },
            },
            clause,
            params,
        ))
    }
    pub fn mark(&self, row: &Row, mut value: Value) -> duckdb::Result<Value> {
        let token = AccountToken {
            version: 1,
            scope: self.page.scope,
            value: row.get(8)?,
            address: row.get(0)?,
        };
        value["_cursor"] = json!(
            serde_json::to_vec(&token)
                .unwrap()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        );
        Ok(value)
    }
    pub fn finish(&self, data: &mut Vec<Value>, limit: usize) -> (bool, Option<String>) {
        self.page.finish(data, limit)
    }
}

pub const PROJECTION: &str =
    "epoch_us(timestamp),coin,trade_id::VARCHAR,coalesce(address,''),rowid";
pub const ORDER: &str = "epoch_us(timestamp),coin,trade_id::VARCHAR,coalesce(address,''),rowid";
pub const PREDICATE: &str =
    "(epoch_us(timestamp),coin,trade_id::VARCHAR,coalesce(address,''),rowid) > (?,?,?,?,?)";

impl Page {
    pub fn reverse(
        endpoint: &str,
        filter: &str,
        cursor: Option<&str>,
        offset: usize,
        params_out: &mut Vec<Db>,
    ) -> Result<(Self, String), Response> {
        let (page, clause) = Self::new(endpoint, filter, &[], cursor, offset, params_out)?;
        let clause = if clause.is_empty() {
            clause
        } else {
            format!(" AND {}", PREDICATE.replace(" > ", " < "))
        };
        Ok((page, clause))
    }
    pub fn new(
        endpoint: &str,
        filter: &str,
        params: &[Db],
        cursor: Option<&str>,
        offset: usize,
        params_out: &mut Vec<Db>,
    ) -> Result<(Self, String), Response> {
        let mut hash = DefaultHasher::new();
        endpoint.hash(&mut hash);
        filter.hash(&mut hash);
        format!("{params:?}").hash(&mut hash);
        let scope = hash.finish();
        let mut clause = String::new();
        if let Some(cursor) = cursor {
            let invalid = || {
                crate::contract::error_response(
                    StatusCode::BAD_REQUEST,
                    "invalid_cursor",
                    "Cursor is invalid or belongs to another query.",
                )
            };
            if offset != 0 {
                return Err(invalid());
            }
            let token = decode(cursor)
                .filter(|t| t.version == 1 && t.scope == scope)
                .ok_or_else(invalid)?;
            if token.rank.is_some() {
                return Err(invalid());
            }
            let (time, market, id, address, rowid) = token.key;
            clause = format!(" AND {PREDICATE}");
            params_out.extend([
                Db::BigInt(time),
                Db::Text(market),
                Db::Text(id),
                Db::Text(address),
                Db::BigInt(rowid),
            ]);
        }
        Ok((Self { scope }, clause))
    }
    pub fn ranked(
        endpoint: &str,
        filter: &str,
        params: &[Db],
        cursor: Option<&str>,
        offset: usize,
        params_out: &mut Vec<Db>,
        rank_expression: &str,
    ) -> Result<(Self, String), Response> {
        let mut hash = DefaultHasher::new();
        endpoint.hash(&mut hash);
        filter.hash(&mut hash);
        format!("{params:?}").hash(&mut hash);
        let scope = hash.finish();
        let mut clause = String::new();
        if let Some(cursor) = cursor {
            let invalid = || {
                crate::contract::error_response(
                    StatusCode::BAD_REQUEST,
                    "invalid_cursor",
                    "Cursor is invalid or belongs to another query.",
                )
            };
            if offset != 0 {
                return Err(invalid());
            }
            let token = decode(cursor)
                .filter(|t| t.version == 1 && t.scope == scope)
                .ok_or_else(invalid)?;
            let rank = token.rank.filter(|r| r.is_finite()).ok_or_else(invalid)?;
            let (time, market, id, address, rowid) = token.key;
            clause =
                format!(" AND ({rank_expression} < ? OR ({rank_expression} = ? AND {PREDICATE}))");
            params_out.extend([
                Db::Double(rank),
                Db::Double(rank),
                Db::BigInt(time),
                Db::Text(market),
                Db::Text(id),
                Db::Text(address),
                Db::BigInt(rowid),
            ]);
        }
        Ok((Self { scope }, clause))
    }
    pub fn mark(&self, row: &Row, index: usize, value: Value) -> duckdb::Result<Value> {
        self.mark_ranked(row, index, value, None)
    }
    pub fn mark_ranked(
        &self,
        row: &Row,
        index: usize,
        mut value: Value,
        rank: Option<f64>,
    ) -> duckdb::Result<Value> {
        value["_cursor"] = json!(self.token(row, index, rank)?);
        Ok(value)
    }
    pub fn token(&self, row: &Row, index: usize, rank: Option<f64>) -> duckdb::Result<String> {
        let token = Token {
            version: 1,
            scope: self.scope,
            key: (
                row.get(index)?,
                row.get(index + 1)?,
                row.get(index + 2)?,
                row.get(index + 3)?,
                row.get(index + 4)?,
            ),
            rank,
        };
        Ok(encode(&token))
    }
    pub fn finish(&self, data: &mut Vec<Value>, limit: usize) -> (bool, Option<String>) {
        let more = data.len() > limit;
        data.truncate(limit);
        let mut next = None;
        for (i, item) in data.iter_mut().enumerate() {
            let token = item.as_object_mut().and_then(|o| o.remove("_cursor"));
            if more && i + 1 == limit {
                next = token.and_then(|v| v.as_str().map(str::to_owned));
            }
        }
        (more, next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use duckdb::Connection;

    fn collect(ranked: bool) -> Vec<String> {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE records(timestamp TIMESTAMP, coin VARCHAR, trade_id VARCHAR, address VARCHAR, price DOUBLE, size DOUBLE);
             INSERT INTO records VALUES
             ('2025-10-10 00:00:00.000001','BTC','1','a',2,1),
             ('2025-10-10 00:00:00.000001','BTC','2','a',2,1),
             ('2025-10-10 00:00:00.000001','ETH','1','b',3,1),
             ('2025-10-10 00:00:00.000001','ETH','1','b',3,1),
             ('2025-10-10 00:00:00.000002','BTC','3','a',1,1)",
        ).unwrap();
        let mut cursor = None;
        let mut ids = Vec::new();
        loop {
            let mut params = Vec::new();
            let (page, clause) = if ranked {
                Page::ranked(
                    "test",
                    "all",
                    &[],
                    cursor.as_deref(),
                    0,
                    &mut params,
                    "price*size",
                )
                .unwrap()
            } else {
                Page::new("test", "all", &[], cursor.as_deref(), 0, &mut params).unwrap()
            };
            let order = if ranked {
                format!("price*size DESC,{ORDER}")
            } else {
                ORDER.into()
            };
            let sql = format!(
                "SELECT trade_id,price*size,{PROJECTION} FROM records WHERE TRUE {clause} ORDER BY {order} LIMIT 2"
            );
            let mut statement = db.prepare(&sql).unwrap();
            let mut rows = statement.query(duckdb::params_from_iter(params)).unwrap();
            let mut data = Vec::new();
            while let Some(row) = rows.next().unwrap() {
                data.push(
                    page.mark_ranked(
                        row,
                        2,
                        json!({"id":row.get::<_, String>(0).unwrap()}),
                        if ranked {
                            Some(row.get(1).unwrap())
                        } else {
                            None
                        },
                    )
                    .unwrap(),
                );
            }
            let (more, next) = page.finish(&mut data, 1);
            assert!(data[0].get("_cursor").is_none());
            ids.push(data[0]["id"].as_str().unwrap().to_owned());
            if !more {
                break;
            }
            cursor = next;
        }
        let cursor = cursor.unwrap();
        assert!(Page::new("other", "all", &[], Some(&cursor), 0, &mut Vec::new()).is_err());
        assert!(Page::new("test", "all", &[], Some(&cursor), 1, &mut Vec::new()).is_err());
        ids
    }

    #[test]
    fn chronological_and_ranked_pages_keep_ties() {
        assert_eq!(collect(false), ["1", "2", "1", "1", "3"]);
        assert_eq!(collect(true), ["1", "1", "1", "2", "3"]);
    }

    #[test]
    fn malformed_cursors_are_rejected() {
        assert!(Page::new("test", "all", &[], Some("invalid"), 0, &mut Vec::new()).is_err());
        assert!(TimePage::new("test", Some("ff"), 0).is_err());
        assert!(AccountPage::new("test", Some("ff"), 0, "a.address", true).is_err());
    }
}
