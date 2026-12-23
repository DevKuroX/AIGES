//! Read-only Exness WebSocket tick stream client (A-11, F-35, F-36, ADR-030: Tokio only in I/O layer).
//!
//! Strictly subscribes to `/v1/server-events/accounts/{id}/ws/ticks` using required
//! subprotocol `exness-ws-protocol`. No order placement, modification, or cancellation
//! messages exist in this module.

use aiges_data::providers::exness::{build_get_signed_headers, ExnessCredentials};
use aiges_data::recorder::{parse_price_json_to_points, LiveTick};
use chrono::{DateTime, Utc};
use futures_util::SinkExt;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

pub const EXNESS_WS_SUBPROTOCOL: &str = "exness-ws-protocol";
pub const EXNESS_WS_USER_AGENT: &str = "AIGES-Recorder/0.1";

pub type ExnessWsStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Why a tick connection could not be established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WsConnectError {
    /// The provider answered the handshake with an HTTP 4xx status (counts as a strike).
    Rejected(String),
    /// Anything else: no route, refused, timeout, TLS, provider 5xx.
    Network(String),
}

impl std::fmt::Display for WsConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rejected(m) | Self::Network(m) => f.write_str(m),
        }
    }
}

/// Request-building errors are local, not provider strikes.
impl From<String> for WsConnectError {
    fn from(message: String) -> Self {
        Self::Network(message)
    }
}

/// Connects to Exness `/ws/ticks` with Ed25519 signing headers and `exness-ws-protocol`,
/// then sends the read-only `ticks` subscription payload.
pub async fn connect_and_subscribe_ticks(
    access_point_https: &str,
    creds: &ExnessCredentials,
    instruments: &[String],
) -> Result<(ExnessWsStream, Option<String>), WsConnectError> {
    let path = format!("/v1/server-events/accounts/{}/ws/ticks", creds.account_id());
    let ws_base = access_point_https
        .replacen("https://", "wss://", 1)
        .trim_end_matches('/')
        .to_string();
    let full_url = format!("{ws_base}{path}");

    let ts_ms = Utc::now().timestamp_millis();
    let signed = build_get_signed_headers(creds.api_key(), creds.signing_key(), &path, ts_ms);

    let mut req = full_url
        .into_client_request()
        .map_err(|e| format!("failed to build WS request: {e}"))?;
    let h = req.headers_mut();
    h.insert("User-Agent", HeaderValue::from_static(EXNESS_WS_USER_AGENT));
    h.insert(
        "Sec-WebSocket-Protocol",
        HeaderValue::from_static(EXNESS_WS_SUBPROTOCOL),
    );
    h.insert(
        "EXN-API-KEY",
        HeaderValue::from_str(&signed.api_key).map_err(|e| e.to_string())?,
    );
    h.insert(
        "EXN-IDEMPOTENCY-KEY",
        HeaderValue::from_str(&signed.idempotency_key).map_err(|e| e.to_string())?,
    );
    h.insert(
        "EXN-TIMESTAMP",
        HeaderValue::from_str(&signed.timestamp).map_err(|e| e.to_string())?,
    );
    h.insert(
        "EXN-SIGN-VERSION",
        HeaderValue::from_str(&signed.sign_version).map_err(|e| e.to_string())?,
    );
    h.insert(
        "EXN-DATA",
        HeaderValue::from_str(&signed.data).map_err(|e| e.to_string())?,
    );
    h.insert(
        "EXN-SIGN",
        HeaderValue::from_str(&signed.sign).map_err(|e| e.to_string())?,
    );

    let (mut stream, resp) = tokio_tungstenite::connect_async(req).await.map_err(|e| {
        let message = format!("WS connect failed: {e}");
        match e {
            tokio_tungstenite::tungstenite::Error::Http(resp)
                if resp.status().is_client_error() =>
            {
                WsConnectError::Rejected(message)
            }
            _ => WsConnectError::Network(message),
        }
    })?;
    let negotiated = resp
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let sub_msg = serde_json::json!({
        "id": format!("aiges-rec-{}", ts_ms),
        "subscribe": {
            "event": "ticks",
            "instruments": instruments,
            "send-last-ticks-on-subscribe": false
        }
    });
    stream
        .send(Message::Text(sub_msg.to_string().into()))
        .await
        .map_err(|e| format!("WS subscribe send failed: {e}"))?;

    Ok((stream, negotiated))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedTick {
    pub instrument: String,
    pub reason: String,
    pub receive_ts_us: i64,
    pub raw_bid: Option<String>,
    pub raw_ask: Option<String>,
    pub raw_event_ts: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WsTickParseOutcome {
    Accepted { instrument: String, tick: LiveTick },
    Rejected(RejectedTick),
    IgnoredNonTick,
}

fn json_value_to_raw_text(val: Option<&serde_json::Value>) -> Option<String> {
    val.map(|v| match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    })
}

/// Parses provider event timestamp from Exness WS tick payload WITHOUT any fallback to local clock (`F-35`).
fn parse_provider_event_ts_us(tick_obj: &serde_json::Value) -> (Option<i64>, Option<String>) {
    let raw_val = tick_obj
        .get("time")
        .or_else(|| tick_obj.get("timestamp"))
        .or_else(|| tick_obj.get("ts"))
        .or_else(|| tick_obj.get("time_msc"));
    let raw_text = json_value_to_raw_text(raw_val);
    let Some(v) = raw_val else {
        return (None, None);
    };
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
            return (Some(dt.with_timezone(&Utc).timestamp_micros()), raw_text);
        }
        if let Ok(n) = trimmed.parse::<i64>() {
            return (normalize_unix_epoch_to_us(n), raw_text);
        }
        return (None, raw_text);
    }
    if let Some(n) = v.as_i64() {
        return (normalize_unix_epoch_to_us(n), raw_text);
    }
    (None, raw_text)
}

fn normalize_unix_epoch_to_us(n: i64) -> Option<i64> {
    if n <= 0 {
        return None;
    }
    if n >= 1_000_000_000_000_000_000 {
        // nanoseconds -> microseconds
        Some(n / 1_000)
    } else if n >= 1_000_000_000_000_000 {
        // already microseconds
        Some(n)
    } else if n >= 1_000_000_000_000 {
        // milliseconds -> microseconds
        n.checked_mul(1_000)
    } else if n >= 1_000_000_000 {
        // seconds -> microseconds
        n.checked_mul(1_000_000)
    } else {
        None
    }
}

/// Extracts the JSON field structure (key names + value JSON types only, no prices) of a WS tick message.
pub fn extract_tick_field_structure(val: &serde_json::Value) -> serde_json::Value {
    fn describe(v: &serde_json::Value) -> serde_json::Value {
        match v {
            serde_json::Value::Object(map) => {
                let mut out = serde_json::Map::new();
                for (k, inner) in map {
                    out.insert(k.clone(), describe(inner));
                }
                serde_json::Value::Object(out)
            }
            serde_json::Value::Array(_) => serde_json::Value::String("array".to_string()),
            serde_json::Value::String(_) => serde_json::Value::String("string".to_string()),
            serde_json::Value::Number(_) => serde_json::Value::String("number".to_string()),
            serde_json::Value::Bool(_) => serde_json::Value::String("bool".to_string()),
            serde_json::Value::Null => serde_json::Value::String("null".to_string()),
        }
    }
    describe(val)
}

/// Parses one Exness WS tick JSON payload with dual timestamps (`F-35`, no `Utc::now()` fallback)
/// and structured rejection auditing (`F-36`).
pub fn parse_exness_ws_tick(
    val: &serde_json::Value,
    receive_ts_us: i64,
    digits_lookup: impl Fn(&str) -> Option<u8>,
) -> WsTickParseOutcome {
    let tick_obj = val.get("tick").unwrap_or(val);
    let has_quote_fields = tick_obj.get("bid").is_some() || tick_obj.get("ask").is_some();
    let Some(inst_raw) = tick_obj.get("instrument").and_then(|v| v.as_str()) else {
        if !has_quote_fields {
            return WsTickParseOutcome::IgnoredNonTick;
        }
        return WsTickParseOutcome::Rejected(RejectedTick {
            instrument: "UNKNOWN".to_string(),
            reason: "missing_instrument".to_string(),
            receive_ts_us,
            raw_bid: json_value_to_raw_text(tick_obj.get("bid")),
            raw_ask: json_value_to_raw_text(tick_obj.get("ask")),
            raw_event_ts: parse_provider_event_ts_us(tick_obj).1,
        });
    };
    if !has_quote_fields && val.get("tick").is_none() {
        return WsTickParseOutcome::IgnoredNonTick;
    }

    let inst = inst_raw.trim().to_ascii_uppercase();
    let raw_bid = json_value_to_raw_text(tick_obj.get("bid"));
    let raw_ask = json_value_to_raw_text(tick_obj.get("ask"));
    let (event_ts_us, raw_event_ts) = parse_provider_event_ts_us(tick_obj);

    let Some(digits) = digits_lookup(&inst) else {
        return WsTickParseOutcome::Rejected(RejectedTick {
            instrument: inst,
            reason: "unknown_instrument".to_string(),
            receive_ts_us,
            raw_bid,
            raw_ask,
            raw_event_ts,
        });
    };

    let Some(bid_pts) = tick_obj
        .get("bid")
        .and_then(|v| parse_price_json_to_points(v, digits))
    else {
        return WsTickParseOutcome::Rejected(RejectedTick {
            instrument: inst,
            reason: "invalid_or_lossy_bid".to_string(),
            receive_ts_us,
            raw_bid,
            raw_ask,
            raw_event_ts,
        });
    };

    let Some(ask_pts) = tick_obj
        .get("ask")
        .and_then(|v| parse_price_json_to_points(v, digits))
    else {
        return WsTickParseOutcome::Rejected(RejectedTick {
            instrument: inst,
            reason: "invalid_or_lossy_ask".to_string(),
            receive_ts_us,
            raw_bid,
            raw_ask,
            raw_event_ts,
        });
    };

    if bid_pts <= 0 {
        return WsTickParseOutcome::Rejected(RejectedTick {
            instrument: inst,
            reason: "non_positive_bid".to_string(),
            receive_ts_us,
            raw_bid,
            raw_ask,
            raw_event_ts,
        });
    }
    if ask_pts < bid_pts {
        return WsTickParseOutcome::Rejected(RejectedTick {
            instrument: inst,
            reason: "crossed_quote".to_string(),
            receive_ts_us,
            raw_bid,
            raw_ask,
            raw_event_ts,
        });
    }

    WsTickParseOutcome::Accepted {
        instrument: inst,
        tick: LiveTick {
            receive_ts_us,
            event_ts_us,
            bid_pts,
            ask_pts,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_dual_timestamps_without_local_fallback_and_audits_rejections() {
        let rx_us = 1_766_300_000_500_000i64;
        let valid = json!({
            "tick": {
                "instrument": "EURUSD",
                "time": "2026-12-21T08:00:01.250000Z",
                "bid": "1.08510",
                "ask": "1.08522"
            }
        });
        match parse_exness_ws_tick(&valid, rx_us, |_| Some(5)) {
            WsTickParseOutcome::Accepted { instrument, tick } => {
                assert_eq!(instrument, "EURUSD");
                assert_eq!(tick.receive_ts_us, rx_us);
                assert!(tick.event_ts_us.is_some());
                assert_ne!(tick.event_ts_us, Some(rx_us));
                assert_eq!(tick.bid_pts, 108_510);
                assert_eq!(tick.ask_pts, 108_522);
            }
            other => panic!("expected Accepted, got {other:?}"),
        }

        // Missing provider timestamp -> event_ts_us MUST stay None (never filled with receive_ts or Utc::now)
        let no_ts = json!({
            "tick": {
                "instrument": "EURUSD",
                "bid": "1.08510",
                "ask": "1.08522"
            }
        });
        match parse_exness_ws_tick(&no_ts, rx_us, |_| Some(5)) {
            WsTickParseOutcome::Accepted { tick, .. } => {
                assert_eq!(tick.receive_ts_us, rx_us);
                assert_eq!(tick.event_ts_us, None);
            }
            other => panic!("expected Accepted with None event_ts_us, got {other:?}"),
        }

        // Crossed quote -> Rejected with raw text preserved (F-36)
        let crossed = json!({
            "tick": {
                "instrument": "EURUSD",
                "bid": "1.08530",
                "ask": "1.08520"
            }
        });
        match parse_exness_ws_tick(&crossed, rx_us, |_| Some(5)) {
            WsTickParseOutcome::Rejected(rej) => {
                assert_eq!(rej.instrument, "EURUSD");
                assert_eq!(rej.reason, "crossed_quote");
                assert_eq!(rej.raw_bid.as_deref(), Some("1.08530"));
                assert_eq!(rej.raw_ask.as_deref(), Some("1.08520"));
            }
            other => panic!("expected Rejected(crossed_quote), got {other:?}"),
        }

        // Zero bid -> Rejected (AUD-P0-WORKER M10)
        let zero = json!({ "tick": { "instrument": "EURUSD", "bid": "0", "ask": "1.08520" } });
        assert!(matches!(
            parse_exness_ws_tick(&zero, rx_us, |_| Some(5)),
            WsTickParseOutcome::Rejected(RejectedTick { ref reason, .. }) if reason == "non_positive_bid"
        ));

        // Epoch seconds, ms, us, and ns all mean the same instant (AUD-P0-WORKER M11)
        for n in [
            1_766_300_000i64,
            1_766_300_000_000,
            1_766_300_000_000_000,
            1_766_300_000_000_000_000,
        ] {
            assert_eq!(normalize_unix_epoch_to_us(n), Some(1_766_300_000_000_000));
        }

        // Lossy decimal -> Rejected
        let lossy = json!({
            "tick": {
                "instrument": "EURUSD",
                "bid": "1.085109",
                "ask": "1.08522"
            }
        });
        assert!(matches!(
            parse_exness_ws_tick(&lossy, rx_us, |_| Some(5)),
            WsTickParseOutcome::Rejected(RejectedTick { ref reason, .. }) if reason == "invalid_or_lossy_bid"
        ));

        // Unknown instrument -> Rejected
        assert!(matches!(
            parse_exness_ws_tick(&valid, rx_us, |_| None),
            WsTickParseOutcome::Rejected(RejectedTick { ref reason, .. }) if reason == "unknown_instrument"
        ));

        // Subscribe ACK without bid/ask -> IgnoredNonTick
        let ack = json!({ "id": "sub-1", "code": 200, "message": "ok" });
        assert_eq!(
            parse_exness_ws_tick(&ack, rx_us, |_| Some(5)),
            WsTickParseOutcome::IgnoredNonTick
        );
    }

    /// P0A-10 F1: real Exness WS ticks carry `bid`/`ask` as JSON numbers printed with ~17
    /// significant digits from `points × 10^-digits` (float noise tail). These are valid quotes
    /// and must be accepted losslessly. Literals below are synthetic shapes (same digit length
    /// as live payloads), not copied live prices.
    #[test]
    fn accepts_json_number_ticks_with_float_noise_tail_and_preserves_wire_text() {
        let rx_us = 1_766_300_000_500_000i64;
        let msg = r#"{"tick":{"instrument":"EURUSD","timestamp":"2026-12-21T08:00:01.250000Z","bid":2.4681300000000004,"ask":2.4681400000000003}}"#;
        let val: serde_json::Value = serde_json::from_str(msg).unwrap();
        match parse_exness_ws_tick(&val, rx_us, |_| Some(5)) {
            WsTickParseOutcome::Accepted { instrument, tick } => {
                assert_eq!(instrument, "EURUSD");
                assert_eq!(tick.bid_pts, 246_813);
                assert_eq!(tick.ask_pts, 246_814);
            }
            other => panic!("expected Accepted for float-noise JSON numbers, got {other:?}"),
        }

        // JPY pair shape: 3 digits, 14 fractional digits of float noise -> exact 3-decimal points.
        let jpy = r#"{"tick":{"instrument":"USDJPY","timestamp":"2026-12-21T08:00:01.250000Z","bid":123.45700000000001,"ask":123.45800000000001}}"#;
        let val: serde_json::Value = serde_json::from_str(jpy).unwrap();
        match parse_exness_ws_tick(&val, rx_us, |_| Some(3)) {
            WsTickParseOutcome::Accepted { tick, .. } => {
                assert_eq!(tick.bid_pts, 123_457);
                assert_eq!(tick.ask_pts, 123_458);
            }
            other => panic!("expected Accepted for JPY float-noise JSON numbers, got {other:?}"),
        }

        // Genuine extra precision (a real 6th decimal) is still rejected, with exact wire text
        // preserved in the audit record (arbitrary_precision).
        let real_extra = r#"{"tick":{"instrument":"EURUSD","timestamp":"2026-12-21T08:00:01.250000Z","bid":2.468135,"ask":2.46814}}"#;
        let val: serde_json::Value = serde_json::from_str(real_extra).unwrap();
        match parse_exness_ws_tick(&val, rx_us, |_| Some(5)) {
            WsTickParseOutcome::Rejected(rej) => {
                assert_eq!(rej.reason, "invalid_or_lossy_bid");
                assert_eq!(rej.raw_bid.as_deref(), Some("2.468135"));
            }
            other => panic!("expected Rejected(invalid_or_lossy_bid), got {other:?}"),
        }
    }
}
