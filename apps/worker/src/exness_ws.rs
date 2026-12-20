//! Read-only Exness WebSocket tick stream client (A-11, ADR-030: Tokio only in I/O layer).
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

/// Connects to Exness `/ws/ticks` with Ed25519 signing headers and `exness-ws-protocol`,
/// then sends the read-only `ticks` subscription payload.
pub async fn connect_and_subscribe_ticks(
    access_point_https: &str,
    creds: &ExnessCredentials,
    instruments: &[String],
) -> Result<(ExnessWsStream, Option<String>), String> {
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

    let (mut stream, resp) = tokio_tungstenite::connect_async(req)
        .await
        .map_err(|e| format!("WS connect failed: {e}"))?;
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

/// Parses one Exness WS tick JSON payload into `(instrument_symbol, LiveTick)` without `f64`.
pub fn parse_exness_ws_tick(
    val: &serde_json::Value,
    digits_lookup: impl Fn(&str) -> Option<u8>,
) -> Option<(String, LiveTick)> {
    let tick_obj = val.get("tick").unwrap_or(val);
    let inst = tick_obj
        .get("instrument")?
        .as_str()?
        .trim()
        .to_ascii_uppercase();
    let digits = digits_lookup(&inst)?;
    let bid_pts = parse_price_json_to_points(tick_obj.get("bid")?, digits)?;
    let ask_pts = parse_price_json_to_points(tick_obj.get("ask")?, digits)?;
    if bid_pts <= 0 || ask_pts < bid_pts {
        return None;
    }
    let ts_us = tick_obj
        .get("time")
        .or_else(|| tick_obj.get("timestamp"))
        .and_then(|v| v.as_str())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc).timestamp_micros())
        .unwrap_or_else(|| Utc::now().timestamp_micros());
    Some((
        inst,
        LiveTick {
            ts_us,
            bid_pts,
            ask_pts,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_exness_ws_tick_losslessly_and_rejects_crossed_quotes() {
        let valid = json!({
            "tick": {
                "instrument": "EURUSD",
                "time": "2026-12-21T08:00:01.250000Z",
                "bid": "1.08510",
                "ask": "1.08522"
            }
        });
        let (inst, t) = parse_exness_ws_tick(&valid, |_| Some(5)).unwrap();
        assert_eq!(inst, "EURUSD");
        assert_eq!(t.bid_pts, 108_510);
        assert_eq!(t.ask_pts, 108_522);

        let crossed = json!({
            "tick": {
                "instrument": "EURUSD",
                "bid": "1.08530",
                "ask": "1.08520"
            }
        });
        assert!(parse_exness_ws_tick(&crossed, |_| Some(5)).is_none());
    }
}
