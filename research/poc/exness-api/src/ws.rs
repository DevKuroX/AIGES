use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

use crate::credentials::ExnessCredentials;
use crate::signing::{build_get_signed_headers, USER_AGENT};

pub const WS_SUBPROTOCOL: &str = "exness-ws-protocol";

#[derive(Debug, Clone, Serialize)]
pub struct WsTickSummary {
    pub started_utc: String,
    pub finished_utc: String,
    pub duration_sec: f64,
    pub negotiated_subprotocol: Option<String>,
    pub ack_received: bool,
    pub ack_code_type: Option<String>,
    pub subscribed_instruments: Vec<String>,
    pub total_ticks: u64,
    pub ticks_per_instrument: BTreeMap<String, u64>,
    pub all_ticks_have_bid_and_ask: bool,
    pub inter_tick_ms_per_instrument: BTreeMap<String, IntervalStats>,
    pub reconnect_tested: bool,
    pub reconnect_succeeded: bool,
    pub ticks_after_reconnect: u64,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IntervalStats {
    pub sample_count: usize,
    pub min_ms: f64,
    pub median_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
}

fn compute_interval_stats(mut vals: Vec<f64>) -> IntervalStats {
    if vals.is_empty() {
        return IntervalStats {
            sample_count: 0,
            min_ms: 0.0,
            median_ms: 0.0,
            p95_ms: 0.0,
            p99_ms: 0.0,
            max_ms: 0.0,
        };
    }
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = vals.len();
    let pct = |p: f64| -> f64 {
        let idx = ((p / 100.0) * ((n - 1) as f64)).round() as usize;
        vals[idx.min(n - 1)]
    };
    IntervalStats {
        sample_count: n,
        min_ms: vals[0],
        median_ms: pct(50.0),
        p95_ms: pct(95.0),
        p99_ms: pct(99.0),
        max_ms: vals[n - 1],
    }
}

async fn connect_signed_ws(
    access_point_https: &str,
    path: &str,
    creds: &ExnessCredentials,
) -> Result<
    (
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        Option<String>,
    ),
    String,
> {
    let ws_base = access_point_https
        .replacen("https://", "wss://", 1)
        .trim_end_matches('/')
        .to_string();
    let full_url = format!("{ws_base}{path}");

    let ts_ms = Utc::now().timestamp_millis();
    let signed = build_get_signed_headers(creds.api_key(), creds.signing_key(), path, ts_ms);

    let mut req = full_url
        .into_client_request()
        .map_err(|e| format!("ws request build error: {e}"))?;
    let h = req.headers_mut();
    h.insert("User-Agent", HeaderValue::from_static(USER_AGENT));
    h.insert(
        "Sec-WebSocket-Protocol",
        HeaderValue::from_static(WS_SUBPROTOCOL),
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

    let (stream, resp) = tokio_tungstenite::connect_async(req)
        .await
        .map_err(|e| format!("ws connect error: {e}"))?;

    let negotiated = resp
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    Ok((stream, negotiated))
}

pub async fn probe_ws_ticks(
    access_point_https: &str,
    creds: &ExnessCredentials,
    instruments: &[String],
    duration_sec: u64,
    test_reconnect: bool,
) -> Result<WsTickSummary, String> {
    let started_utc = Utc::now().to_rfc3339();
    let path = format!("/v1/server-events/accounts/{}/ws/ticks", creds.account_id());

    let (mut stream, negotiated) = connect_signed_ws(access_point_https, &path, creds).await?;

    let sub_msg = serde_json::json!({
        "id": "poc05-ticks-1",
        "subscribe": {
            "event": "ticks",
            "instruments": instruments,
            "send-last-ticks-on-subscribe": true
        }
    });
    stream
        .send(Message::Text(sub_msg.to_string().into()))
        .await
        .map_err(|e| format!("ws send subscribe error: {e}"))?;

    let mut ack_received = false;
    let mut ack_code_type: Option<String> = None;
    let mut total_ticks = 0u64;
    let mut ticks_per_inst: BTreeMap<String, u64> = BTreeMap::new();
    let mut all_bid_ask = true;
    let mut last_seen: BTreeMap<String, Instant> = BTreeMap::new();
    let mut intervals: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut notes = Vec::new();

    let start_inst = Instant::now();
    let first_phase_sec = if test_reconnect && duration_sec >= 20 {
        duration_sec - 10
    } else {
        duration_sec
    };
    let deadline = start_inst + Duration::from_secs(first_phase_sec);

    while Instant::now() < deadline {
        let rem = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(rem.min(Duration::from_secs(5)), stream.next()).await {
            Ok(Some(Ok(Message::Text(txt)))) => {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                    if let Some(code) = val.get("code") {
                        ack_received = true;
                        ack_code_type = Some(if code.is_number() {
                            "int".to_string()
                        } else if code.is_string() {
                            "string".to_string()
                        } else {
                            "other".to_string()
                        });
                    }
                    let tick_obj = val.get("tick").unwrap_or(&val);
                    if let Some(inst) = tick_obj.get("instrument").and_then(|v| v.as_str()) {
                        let has_bid = tick_obj.get("bid").is_some();
                        let has_ask = tick_obj.get("ask").is_some();
                        if !(has_bid && has_ask) {
                            all_bid_ask = false;
                        }
                        total_ticks += 1;
                        *ticks_per_inst.entry(inst.to_string()).or_insert(0) += 1;
                        let now_i = Instant::now();
                        if let Some(prev) = last_seen.insert(inst.to_string(), now_i) {
                            let dt_ms =
                                now_i.saturating_duration_since(prev).as_secs_f64() * 1000.0;
                            intervals.entry(inst.to_string()).or_default().push(dt_ms);
                        }
                    }
                }
            }
            Ok(Some(Ok(Message::Ping(p)))) => {
                let _ = stream.send(Message::Pong(p)).await;
            }
            Ok(Some(Ok(Message::Close(f)))) => {
                notes.push(format!("server closed ws during phase 1: {f:?}"));
                break;
            }
            Ok(Some(Err(e))) => {
                notes.push(format!("ws read error: {e}"));
                break;
            }
            Ok(None) => {
                notes.push("ws stream ended".to_string());
                break;
            }
            Err(_) => {}
            _ => {}
        }
    }

    let _ = stream.close(None).await;

    let mut reconnect_succeeded = false;
    let mut ticks_after_reconnect = 0u64;
    if test_reconnect {
        tokio::time::sleep(Duration::from_secs(1)).await;
        match connect_signed_ws(access_point_https, &path, creds).await {
            Ok((mut stream2, _)) => {
                let sub2 = serde_json::json!({
                    "id": "poc05-ticks-reconnect",
                    "subscribe": {
                        "event": "ticks",
                        "instruments": instruments,
                        "send-last-ticks-on-subscribe": true
                    }
                });
                if stream2
                    .send(Message::Text(sub2.to_string().into()))
                    .await
                    .is_ok()
                {
                    let recon_deadline = Instant::now() + Duration::from_secs(10);
                    while Instant::now() < recon_deadline {
                        match tokio::time::timeout(Duration::from_secs(3), stream2.next()).await {
                            Ok(Some(Ok(Message::Text(txt)))) => {
                                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                                    if val.get("code").is_some() {
                                        reconnect_succeeded = true;
                                    }
                                    let tick_obj = val.get("tick").unwrap_or(&val);
                                    if tick_obj.get("instrument").is_some() {
                                        ticks_after_reconnect += 1;
                                    }
                                }
                            }
                            Ok(Some(Ok(Message::Ping(p)))) => {
                                let _ = stream2.send(Message::Pong(p)).await;
                            }
                            _ => break,
                        }
                    }
                }
                let _ = stream2.close(None).await;
            }
            Err(e) => {
                notes.push(format!("reconnect failed: {e}"));
            }
        }
    }

    let inter_tick_ms_per_instrument = intervals
        .into_iter()
        .map(|(k, v)| (k, compute_interval_stats(v)))
        .collect();

    Ok(WsTickSummary {
        started_utc,
        finished_utc: Utc::now().to_rfc3339(),
        duration_sec: start_inst.elapsed().as_secs_f64(),
        negotiated_subprotocol: negotiated,
        ack_received,
        ack_code_type,
        subscribed_instruments: instruments.to_vec(),
        total_ticks,
        ticks_per_instrument: ticks_per_inst,
        all_ticks_have_bid_and_ask: all_bid_ask,
        inter_tick_ms_per_instrument,
        reconnect_tested: test_reconnect,
        reconnect_succeeded,
        ticks_after_reconnect,
        notes,
    })
}
