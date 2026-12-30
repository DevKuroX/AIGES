//! Canonical ledger form of one SAKSI fill and its pure reconstruction (P0C-03; `FR-SAKSI-07`,
//! `SAKSI-C13`, `TP-07`).
//!
//! Three canonical JSON texts describe a result completely:
//! - **input**: every field of [`FillInput`] except the quotes, in the layout of the fixtures
//!   in `tests/saksi_reference/fixtures` (so the Python evaluator reads it as it is), plus
//!   `params.params_version` and `instrument.tick_points`;
//! - **price record**: `{"ticks": [[t, seq, bid, ask(, received_t)], ...]}`, stored as a file
//!   named by its SHA-256;
//! - **output**: the outcome in the layout of `tests/saksi_reference/expected`.
//!
//! Canonical text is compact JSON with keys sorted, decimals as strings and integers as
//! integers; floats never appear. Its hash is the lowercase hex SHA-256 of the UTF-8 bytes.

use std::str::FromStr;

use aiges_domain::Decimal;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::fill::{
    simulate_fill, Bar, ConversionSource, ConversionUsed, ExitEvent, FillDirection, FillInput,
    FillInstrument, FillOutcome, FillParams, FillSignal, Interval, PriceInput, QualityParams,
    Quote, SwapProfile, SwapSource, FILL_SIMULATOR_VERSION,
};

/// `params.version` of fixtures that do not name one (as the fixture reader in the tests).
pub const FIXTURE_PARAMS_VERSION: &str = "saksi-reference-fixture-v1";
/// Layout version of the three canonical texts above.
pub const LEDGER_FORMAT_VERSION: &str = "aiges-saksi-fill-ledger-v1";

/// Owned form of a [`FillInput`] together with the fixture id.
#[derive(Clone, Debug)]
pub struct LedgerInput {
    pub id: String,
    pub instrument: FillInstrument,
    pub account_ccy: String,
    pub params: FillParams,
    pub signal: FillSignal,
    pub quotes: Vec<Quote>,
    pub entry_bars: Vec<Bar>,
    pub bars_after_fill: Vec<Bar>,
    pub non_tradable: Vec<Interval>,
    pub exit_events: Vec<ExitEvent>,
    /// `exit_events` was present in the input (an empty list is still a list).
    pub has_exit_events: bool,
    pub lockouts: Vec<Interval>,
    pub cancel_confirmed: bool,
    pub conversion: Option<ConversionSource>,
}

impl LedgerInput {
    /// Reads a reference fixture (with its ticks). Missing `params_version` and `tick_points`
    /// take the fixture defaults.
    pub fn from_fixture(v: &Value) -> Result<Self, String> {
        parse_input(v, false)
    }

    /// Reads a stored input and its price record. Every field must be present.
    pub fn from_ledger(input: &Value, price_record: &Value) -> Result<Self, String> {
        let mut li = parse_input(input, true)?;
        li.quotes = parse_price_record(price_record)?;
        Ok(li)
    }

    pub fn fill_input(&self) -> FillInput<'_> {
        FillInput {
            instrument: &self.instrument,
            account_ccy: &self.account_ccy,
            params: &self.params,
            signal: &self.signal,
            quotes: &self.quotes,
            entry_bars: &self.entry_bars,
            bars_after_fill: &self.bars_after_fill,
            non_tradable: &self.non_tradable,
            exit_events: &self.exit_events,
            lockouts: &self.lockouts,
            cancel_confirmed: self.cancel_confirmed,
            conversion: self.conversion,
        }
    }

    /// The input without quotes, in fixture layout.
    pub fn input_json(&self) -> Value {
        let mut top = Map::new();
        top.insert("id".into(), self.id.clone().into());
        let ins = &self.instrument;
        let mut im = Map::new();
        im.insert("symbol".into(), ins.symbol.clone().into());
        im.insert("digits".into(), ins.digits.into());
        im.insert("contract_size".into(), dec_v(ins.contract_size));
        im.insert("lot_step".into(), dec_v(ins.lot_step));
        im.insert("lot_min".into(), dec_v(ins.lot_min));
        im.insert("base_ccy".into(), ins.base_ccy.clone().into());
        im.insert("quote_ccy".into(), ins.quote_ccy.clone().into());
        im.insert("tick_points".into(), ins.tick_points.into());
        top.insert("instrument".into(), Value::Object(im));
        top.insert("account_ccy".into(), self.account_ccy.clone().into());

        let p = &self.params;
        let mut pm = Map::new();
        pm.insert("params_version".into(), p.version.clone().into());
        pm.insert("latency_ms".into(), p.latency_ms.into());
        pm.insert("slippage_points".into(), p.slippage_points.into());
        pm.insert(
            "commission_per_lot_side".into(),
            dec_v(p.commission_per_lot_side),
        );
        pm.insert("lots".into(), dec_v(p.lots));
        if let Some(sw) = &p.swap {
            pm.insert("swap".into(), swap_v(sw));
        }
        for (k, v) in [
            ("max_feed_gap_ms", p.quality.max_feed_gap_ms),
            ("reference_spread_points", p.quality.reference_spread_points),
            ("spread_spike_multiple", p.quality.spread_spike_multiple),
            ("max_clock_skew_ms", p.quality.max_clock_skew_ms),
        ] {
            if let Some(v) = v {
                pm.insert(k.into(), v.into());
            }
        }
        top.insert("params".into(), Value::Object(pm));

        let sg = &self.signal;
        let mut sm = Map::new();
        sm.insert("signal_id".into(), sg.signal_id.clone().into());
        sm.insert(
            "direction".into(),
            match sg.direction {
                FillDirection::Long => "long",
                FillDirection::Short => "short",
            }
            .into(),
        );
        sm.insert("t0".into(), fmt_iso(sg.t0).into());
        if let Some(t) = sg.account_eval_t {
            sm.insert("account_eval_t".into(), fmt_iso(t).into());
        }
        sm.insert("entry_type".into(), "limit".into());
        sm.insert(
            "entry_zone".into(),
            Value::Array(vec![price_v(&sg.entry_zone.0), price_v(&sg.entry_zone.1)]),
        );
        sm.insert("sl".into(), price_v(&sg.sl));
        sm.insert("tp".into(), opt(sg.tp.as_ref(), price_v));
        sm.insert("expiry".into(), fmt_iso(sg.expiry).into());
        sm.insert("timeout".into(), fmt_iso(sg.timeout).into());
        top.insert("signal".into(), Value::Object(sm));

        top.insert("bars".into(), self.entry_bars.iter().map(bar_v).collect());
        top.insert(
            "bars_after_fill".into(),
            self.bars_after_fill.iter().map(bar_v).collect(),
        );
        top.insert(
            "non_tradable".into(),
            self.non_tradable.iter().map(interval_v).collect(),
        );
        if self.has_exit_events {
            top.insert(
                "exit_events".into(),
                self.exit_events
                    .iter()
                    .map(|e| {
                        serde_json::json!({
                            "event_id": e.event_id,
                            "signal_id": e.signal_id,
                            "seq": e.seq,
                            "t": fmt_iso(e.t),
                        })
                    })
                    .collect(),
            );
        }
        top.insert(
            "lockouts".into(),
            self.lockouts.iter().map(interval_v).collect(),
        );
        top.insert("cancel_confirmed".into(), self.cancel_confirmed.into());
        if let Some(ConversionSource::OwnPair) = self.conversion {
            top.insert(
                "conversion".into(),
                serde_json::json!({"pair": self.instrument.symbol}),
            );
        }
        Value::Object(top)
    }

    /// The quotes as a price record.
    pub fn price_record_json(&self) -> Value {
        let ticks = self
            .quotes
            .iter()
            .map(|q| {
                let mut a = vec![
                    Value::from(q.t),
                    Value::from(q.seq),
                    Value::from(q.bid),
                    Value::from(q.ask),
                ];
                if let Some(r) = q.received_t {
                    a.push(Value::from(r));
                }
                Value::Array(a)
            })
            .collect::<Vec<_>>();
        serde_json::json!({ "ticks": ticks })
    }
}

fn dec_v(x: Decimal) -> Value {
    Value::from(x.to_string())
}

fn price_v(p: &PriceInput) -> Value {
    match p {
        PriceInput::Points(x) => Value::from(*x),
        PriceInput::Decimal(d) => dec_v(*d),
    }
}

fn interval_v(iv: &Interval) -> Value {
    Value::Array(vec![fmt_iso(iv.start).into(), fmt_iso(iv.end).into()])
}

fn bar_v(b: &Bar) -> Value {
    serde_json::json!({
        "open_t": fmt_iso(b.open_t),
        "close_t": fmt_iso(b.close_t),
        "open": b.open,
        "high": b.high,
        "low": b.low,
        "close": b.close,
    })
}

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

fn swap_v(sw: &SwapProfile) -> Value {
    let mut mult = Map::new();
    for (d, m) in DAYS.iter().zip(sw.multipliers.iter()) {
        mult.insert((*d).into(), (*m).into());
    }
    serde_json::json!({
        "long_points_per_lot": sw.long_points_per_lot.to_string(),
        "short_points_per_lot": sw.short_points_per_lot.to_string(),
        "rollover_time_utc": format!("{:02}:{:02}", sw.rollover_minute_utc / 60, sw.rollover_minute_utc % 60),
        "multipliers": Value::Object(mult),
        "source": match sw.source {
            SwapSource::Observed => "observed",
            SwapSource::Estimated => "estimated",
        },
        "swap_free": sw.swap_free,
    })
}

/// Reads a price record `{"ticks": [...]}`.
pub fn parse_price_record(v: &Value) -> Result<Vec<Quote>, String> {
    let m = obj(v, "price record", &["ticks"])?;
    let ticks = req(m, "ticks")?
        .as_array()
        .ok_or("price record `ticks` not an array")?;
    ticks.iter().map(tick).collect()
}

/// Canonical text of a JSON value: compact, keys sorted (the workspace `serde_json` keeps
/// objects in a sorted map).
pub fn canonical_text(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Searchable columns stored beside the output (they must agree with it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SummaryColumns {
    pub status: String,
    pub account_ccy: String,
    pub total_pnl: Option<String>,
    pub r_multiple: Option<String>,
}

impl SummaryColumns {
    /// Derives the columns from a stored input and output.
    pub fn from_json(input: &Value, output: &Value) -> Result<Self, String> {
        let status = output
            .get("status")
            .and_then(Value::as_str)
            .ok_or("output has no `status`")?
            .to_string();
        let account_ccy = input
            .get("account_ccy")
            .and_then(Value::as_str)
            .ok_or("input has no `account_ccy`")?
            .to_string();
        let money_field = |k: &str| -> Result<Option<String>, String> {
            match output.get("money").and_then(|m| m.get(k)) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(x)) => Ok(Some(x.clone())),
                Some(other) => Err(format!("money.{k} is not text: {other}")),
            }
        };
        Ok(Self {
            status,
            account_ccy,
            total_pnl: money_field("total_pnl")?,
            r_multiple: money_field("R")?,
        })
    }
}

/// One result in the form the ledger stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedgerRecord {
    pub simulator_version: String,
    pub input_json: String,
    pub input_sha256: String,
    pub price_record_json: String,
    pub price_record_sha256: String,
    pub output_json: String,
    pub output_sha256: String,
    pub summary: SummaryColumns,
}

/// Runs the simulator on `input` and returns the texts to store.
pub fn simulate_record(input: &LedgerInput) -> Result<LedgerRecord, ReconstructError> {
    let outcome = simulate_fill(&input.fill_input())
        .map_err(|e| ReconstructError::Simulation(format!("{e:?}")))?;
    let input_v = input.input_json();
    let output_v = outcome_json(&outcome, input.has_exit_events);
    let input_json = canonical_text(&input_v);
    let price_record_json = canonical_text(&input.price_record_json());
    let output_json = canonical_text(&output_v);
    let summary =
        SummaryColumns::from_json(&input_v, &output_v).map_err(ReconstructError::InvalidInput)?;
    Ok(LedgerRecord {
        simulator_version: FILL_SIMULATOR_VERSION.to_string(),
        input_sha256: sha256_hex(input_json.as_bytes()),
        price_record_sha256: sha256_hex(price_record_json.as_bytes()),
        output_sha256: sha256_hex(output_json.as_bytes()),
        input_json,
        price_record_json,
        output_json,
        summary,
    })
}

/// A stored result as read back from the ledger.
#[derive(Clone, Copy, Debug)]
pub struct StoredResult<'a> {
    pub simulator_version: &'a str,
    pub input_json: &'a str,
    pub input_sha256: &'a str,
    pub price_record_sha256: &'a str,
    pub output_json: &'a str,
    pub output_sha256: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReconstructError {
    /// The run was made by another simulator version: not comparable, not a different result.
    VersionMismatch {
        stored: String,
        current: String,
    },
    /// The price record file is missing (`found_sha256: None`) or not the one referenced.
    PriceRecordMismatch {
        expected_sha256: String,
        found_sha256: Option<String>,
    },
    /// The stored input text does not match its stored hash.
    InputHashMismatch {
        stored: String,
        computed: String,
    },
    /// The stored output text does not match its stored hash.
    OutputHashMismatch {
        stored: String,
        computed: String,
    },
    InvalidInput(String),
    Simulation(String),
    /// Re-running the simulator gave another output; `fields` names the differing keys.
    OutputDiffers {
        stored_sha256: String,
        recomputed_sha256: String,
        fields: Vec<String>,
    },
}

/// Re-runs the simulator from a stored result and its price record bytes and checks that the
/// output hash is the same. Pure: no file or database access.
pub fn reconstruct(
    row: &StoredResult<'_>,
    price_record: Option<&[u8]>,
) -> Result<(), ReconstructError> {
    if row.simulator_version != FILL_SIMULATOR_VERSION {
        return Err(ReconstructError::VersionMismatch {
            stored: row.simulator_version.to_string(),
            current: FILL_SIMULATOR_VERSION.to_string(),
        });
    }
    let found = price_record.map(sha256_hex);
    let price_bytes = match price_record {
        Some(b) if found.as_deref() == Some(row.price_record_sha256) => b,
        _ => {
            return Err(ReconstructError::PriceRecordMismatch {
                expected_sha256: row.price_record_sha256.to_string(),
                found_sha256: found,
            })
        }
    };
    let input_sha = sha256_hex(row.input_json.as_bytes());
    if input_sha != row.input_sha256 {
        return Err(ReconstructError::InputHashMismatch {
            stored: row.input_sha256.to_string(),
            computed: input_sha,
        });
    }
    let output_sha = sha256_hex(row.output_json.as_bytes());
    if output_sha != row.output_sha256 {
        return Err(ReconstructError::OutputHashMismatch {
            stored: row.output_sha256.to_string(),
            computed: output_sha,
        });
    }
    let bad = |e: String| ReconstructError::InvalidInput(e);
    let input_v: Value = serde_json::from_str(row.input_json).map_err(|e| bad(e.to_string()))?;
    let price_v: Value = serde_json::from_slice(price_bytes).map_err(|e| bad(e.to_string()))?;
    let input = LedgerInput::from_ledger(&input_v, &price_v).map_err(bad)?;
    let rec = simulate_record(&input)?;
    if rec.input_json != row.input_json {
        return Err(bad(
            "stored input is not in canonical form (re-serialised text differs)".into(),
        ));
    }
    if rec.output_sha256 != row.output_sha256 {
        let stored: Value =
            serde_json::from_str(row.output_json).map_err(|e| bad(e.to_string()))?;
        let again: Value =
            serde_json::from_str(&rec.output_json).map_err(|e| bad(e.to_string()))?;
        return Err(ReconstructError::OutputDiffers {
            stored_sha256: row.output_sha256.to_string(),
            recomputed_sha256: rec.output_sha256,
            fields: differing_fields(&stored, &again),
        });
    }
    Ok(())
}

fn differing_fields(a: &Value, b: &Value) -> Vec<String> {
    let (Some(am), Some(bm)) = (a.as_object(), b.as_object()) else {
        return vec!["<root>".into()];
    };
    let mut keys: Vec<&String> = am.keys().chain(bm.keys()).collect();
    keys.sort();
    keys.dedup();
    let mut out = Vec::new();
    for k in keys {
        match (am.get(k), bm.get(k)) {
            (Some(Value::Object(x)), Some(Value::Object(y))) if k == "money" => {
                let sub = differing_fields(&Value::Object(x.clone()), &Value::Object(y.clone()));
                out.extend(sub.into_iter().map(|s| format!("money.{s}")));
            }
            (x, y) if x != y => out.push(k.clone()),
            _ => {}
        }
    }
    out
}

/// The outcome in the layout of `tests/saksi_reference/expected`.
pub fn outcome_json(o: &FillOutcome, has_exit_events: bool) -> Value {
    outcome_value(o, has_exit_events)
}

type R<T> = Result<T, String>;

fn obj<'a>(v: &'a Value, what: &str, allowed: &[&str]) -> R<&'a Map<String, Value>> {
    let m = v
        .as_object()
        .ok_or_else(|| format!("{what}: not an object"))?;
    for k in m.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(format!("{what}: unknown key `{k}`"));
        }
    }
    Ok(m)
}

fn req<'a>(m: &'a Map<String, Value>, k: &str) -> R<&'a Value> {
    m.get(k).ok_or_else(|| format!("missing key `{k}`"))
}

fn s(v: &Value) -> R<String> {
    v.as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("not a string: {v}"))
}

fn i(v: &Value) -> R<i64> {
    v.as_i64().ok_or_else(|| format!("not an integer: {v}"))
}

fn dec(v: &Value) -> R<Decimal> {
    Decimal::from_str(&s(v)?).map_err(|e| format!("bad decimal {v}: {e}"))
}

fn iso(v: &Value) -> R<i64> {
    let t = s(v)?;
    chrono::DateTime::parse_from_rfc3339(&t)
        .map(|d| d.timestamp_millis())
        .map_err(|e| format!("bad time {t}: {e}"))
}

fn fmt_iso(t: i64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(t)
        .map(|d| d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
        .unwrap_or_default()
}

fn price(v: &Value) -> R<PriceInput> {
    if let Some(p) = v.as_i64() {
        return Ok(PriceInput::Points(p));
    }
    Ok(PriceInput::Decimal(dec(v)?))
}

fn interval(v: &Value) -> R<Interval> {
    let a = v.as_array().ok_or("interval not an array")?;
    if a.len() != 2 {
        return Err("interval must have 2 items".into());
    }
    Ok(Interval {
        start: iso(&a[0])?,
        end: iso(&a[1])?,
    })
}

fn bar(v: &Value) -> R<Bar> {
    let m = obj(
        v,
        "bar",
        &["open_t", "close_t", "open", "high", "low", "close"],
    )?;
    Ok(Bar {
        open_t: iso(req(m, "open_t")?)?,
        close_t: iso(req(m, "close_t")?)?,
        open: i(req(m, "open")?)?,
        high: i(req(m, "high")?)?,
        low: i(req(m, "low")?)?,
        close: i(req(m, "close")?)?,
    })
}

fn list<T>(m: &Map<String, Value>, k: &str, f: fn(&Value) -> R<T>) -> R<Vec<T>> {
    match m.get(k) {
        None => Ok(Vec::new()),
        Some(v) => v
            .as_array()
            .ok_or_else(|| format!("`{k}` not an array"))?
            .iter()
            .map(f)
            .collect(),
    }
}

fn tick(v: &Value) -> R<Quote> {
    let a = v.as_array().ok_or("tick not an array")?;
    if a.len() != 4 && a.len() != 5 {
        return Err(format!("tick must have 4 or 5 items: {v}"));
    }
    Ok(Quote {
        t: i(&a[0])?,
        seq: u64::try_from(i(&a[1])?).map_err(|e| e.to_string())?,
        bid: i(&a[2])?,
        ask: i(&a[3])?,
        received_t: a.get(4).map(i).transpose()?,
    })
}

fn swap(v: &Value) -> R<SwapProfile> {
    let m = obj(
        v,
        "swap",
        &[
            "long_points_per_lot",
            "short_points_per_lot",
            "rollover_time_utc",
            "multipliers",
            "source",
            "swap_free",
        ],
    )?;
    let hm = s(req(m, "rollover_time_utc")?)?;
    let (h, mi) = hm.split_once(':').ok_or("rollover_time_utc not HH:MM")?;
    let minute = h.parse::<u32>().map_err(|e| e.to_string())? * 60
        + mi.parse::<u32>().map_err(|e| e.to_string())?;
    let mm = obj(
        req(m, "multipliers")?,
        "multipliers",
        &["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    )?;
    let mut mult = [0u32; 7];
    for (idx, day) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        .iter()
        .enumerate()
    {
        mult[idx] = u32::try_from(i(req(mm, day)?)?).map_err(|e| e.to_string())?;
    }
    let source = match s(req(m, "source")?)?.as_str() {
        "observed" => SwapSource::Observed,
        "estimated" => SwapSource::Estimated,
        other => return Err(format!("unknown swap source {other}")),
    };
    Ok(SwapProfile {
        long_points_per_lot: dec(req(m, "long_points_per_lot")?)?,
        short_points_per_lot: dec(req(m, "short_points_per_lot")?)?,
        rollover_minute_utc: minute,
        multipliers: mult,
        source,
        swap_free: m
            .get("swap_free")
            .map(|v| v.as_bool().ok_or("swap_free not bool"))
            .transpose()?
            .unwrap_or(false),
    })
}

fn parse_input(v: &Value, strict: bool) -> R<LedgerInput> {
    let top = obj(
        v,
        "fixture",
        &[
            "id",
            "instrument",
            "account_ccy",
            "params",
            "signal",
            "ticks",
            "bars",
            "bars_after_fill",
            "non_tradable",
            "exit_events",
            "conversion",
            "lockouts",
            "cancel_confirmed",
        ],
    )?;
    let id = s(req(top, "id")?)?;
    let im = obj(
        req(top, "instrument")?,
        "instrument",
        &[
            "symbol",
            "digits",
            "contract_size",
            "lot_step",
            "lot_min",
            "base_ccy",
            "quote_ccy",
            "tick_points",
        ],
    )?;
    let instrument = FillInstrument {
        symbol: s(req(im, "symbol")?)?,
        digits: u32::try_from(i(req(im, "digits")?)?).map_err(|e| e.to_string())?,
        contract_size: dec(req(im, "contract_size")?)?,
        lot_step: dec(req(im, "lot_step")?)?,
        lot_min: dec(req(im, "lot_min")?)?,
        base_ccy: s(req(im, "base_ccy")?)?,
        quote_ccy: s(req(im, "quote_ccy")?)?,
        tick_points: match im.get("tick_points") {
            Some(v) => i(v)?,
            None if !strict => 1,
            None => return Err("missing key `tick_points`".into()),
        },
    };
    let pm = obj(
        req(top, "params")?,
        "params",
        &[
            "latency_ms",
            "slippage_points",
            "commission_per_lot_side",
            "lots",
            "swap",
            "max_feed_gap_ms",
            "reference_spread_points",
            "spread_spike_multiple",
            "max_clock_skew_ms",
            "params_version",
        ],
    )?;
    let opt_i = |k: &str| pm.get(k).map(i).transpose();
    let params = FillParams {
        version: match pm.get("params_version") {
            Some(v) => s(v)?,
            None if !strict => FIXTURE_PARAMS_VERSION.into(),
            None => return Err("missing key `params_version`".into()),
        },
        latency_ms: i(req(pm, "latency_ms")?)?,
        slippage_points: i(req(pm, "slippage_points")?)?,
        commission_per_lot_side: dec(req(pm, "commission_per_lot_side")?)?,
        lots: dec(req(pm, "lots")?)?,
        swap: pm.get("swap").map(swap).transpose()?,
        quality: QualityParams {
            max_feed_gap_ms: opt_i("max_feed_gap_ms")?,
            reference_spread_points: opt_i("reference_spread_points")?,
            spread_spike_multiple: opt_i("spread_spike_multiple")?,
            max_clock_skew_ms: opt_i("max_clock_skew_ms")?,
        },
    };
    let sm = obj(
        req(top, "signal")?,
        "signal",
        &[
            "signal_id",
            "direction",
            "t0",
            "account_eval_t",
            "entry_type",
            "entry_zone",
            "sl",
            "tp",
            "expiry",
            "timeout",
        ],
    )?;
    if s(req(sm, "entry_type")?)? != "limit" {
        return Err("only entry_type limit is defined for P0 (SAKSI-C01)".into());
    }
    let zone = req(sm, "entry_zone")?
        .as_array()
        .ok_or("entry_zone not an array")?;
    if zone.len() != 2 {
        return Err("entry_zone must have 2 items".into());
    }
    let signal = FillSignal {
        signal_id: s(req(sm, "signal_id")?)?,
        direction: match s(req(sm, "direction")?)?.as_str() {
            "long" => FillDirection::Long,
            "short" => FillDirection::Short,
            other => return Err(format!("unknown direction {other}")),
        },
        t0: iso(req(sm, "t0")?)?,
        account_eval_t: sm.get("account_eval_t").map(iso).transpose()?,
        entry_zone: (price(&zone[0])?, price(&zone[1])?),
        sl: price(req(sm, "sl")?)?,
        tp: match sm.get("tp") {
            None | Some(Value::Null) => None,
            Some(v) => Some(price(v)?),
        },
        expiry: iso(req(sm, "expiry")?)?,
        timeout: iso(req(sm, "timeout")?)?,
    };
    if strict && top.contains_key("ticks") {
        return Err("ledger input must not carry ticks: they live in the price record".into());
    }
    let quotes = list(top, "ticks", tick)?;
    let exit_events = list(top, "exit_events", |v| {
        let m = obj(v, "exit_event", &["event_id", "signal_id", "seq", "t"])?;
        Ok(ExitEvent {
            event_id: s(req(m, "event_id")?)?,
            signal_id: s(req(m, "signal_id")?)?,
            seq: u64::try_from(i(req(m, "seq")?)?).map_err(|e| e.to_string())?,
            t: iso(req(m, "t")?)?,
        })
    })?;
    let conversion = match top.get("conversion") {
        None => None,
        Some(v) => {
            let m = obj(v, "conversion", &["pair"])?;
            if s(req(m, "pair")?)? != instrument.symbol {
                return Err("conversion through another pair is not supported".into());
            }
            Some(ConversionSource::OwnPair)
        }
    };
    Ok(LedgerInput {
        id,
        account_ccy: s(req(top, "account_ccy")?)?,
        params,
        signal,
        quotes,
        entry_bars: list(top, "bars", bar)?,
        bars_after_fill: list(top, "bars_after_fill", bar)?,
        non_tradable: list(top, "non_tradable", interval)?,
        has_exit_events: top.contains_key("exit_events"),
        exit_events,
        lockouts: list(top, "lockouts", interval)?,
        cancel_confirmed: top
            .get("cancel_confirmed")
            .map(|v| v.as_bool().ok_or("cancel_confirmed not bool"))
            .transpose()?
            .unwrap_or(true),
        conversion,
        instrument,
    })
}

fn opt<T>(v: Option<T>, f: impl Fn(T) -> Value) -> Value {
    v.map(f).unwrap_or(Value::Null)
}

/// The outcome in the layout of `expected/*.json` (versions are checked separately).
fn outcome_value(o: &FillOutcome, has_exit_events: bool) -> Value {
    let mut m = Map::new();
    m.insert("status".into(), o.status.as_str().into());
    m.insert("fill_t".into(), opt(o.fill, |f| fmt_iso(f.t).into()));
    m.insert("fill_price".into(), opt(o.fill, |f| f.price.into()));
    m.insert("fill_kind".into(), opt(o.fill, |f| f.kind.as_str().into()));
    m.insert(
        "zone_flag".into(),
        opt(o.fill.and_then(|f| f.zone_flag), |z| z.as_str().into()),
    );
    m.insert("exit_t".into(), opt(o.exit, |x| fmt_iso(x.t).into()));
    m.insert("exit_price".into(), opt(o.exit, |x| x.price.into()));
    m.insert(
        "exit_reason".into(),
        opt(o.exit, |x| x.reason.as_str().into()),
    );
    m.insert("ambiguous".into(), o.ambiguous.into());
    if let Some(sm) = o.stale_mark {
        m.insert("stale_mark".into(), sm.into());
    }
    if let Some(c) = o.cancel_t {
        m.insert("cancel_t".into(), fmt_iso(c).into());
    }
    if !o.notes.is_empty() {
        m.insert(
            "notes".into(),
            o.notes.iter().map(|n| Value::from(n.to_string())).collect(),
        );
    }
    if has_exit_events {
        m.insert(
            "exit_event_log".into(),
            o.exit_event_log
                .iter()
                .map(|e| serde_json::json!({"event_id": e.event_id, "result": e.result.as_str()}))
                .collect(),
        );
    }
    if !o.quality.is_empty() {
        let q = &o.quality;
        let mut qm = Map::new();
        let idx = |v: &Vec<usize>| Value::from(v.clone());
        if !q.feed_gaps.is_empty() {
            qm.insert(
                "feed_gaps".into(),
                q.feed_gaps
                    .iter()
                    .map(|(a, b)| serde_json::json!([fmt_iso(*a), fmt_iso(*b)]))
                    .collect(),
            );
        }
        for (k, v) in [
            ("out_of_order", &q.out_of_order),
            ("duplicates", &q.duplicates),
            ("invalid", &q.invalid),
            ("spread_spikes", &q.spread_spikes),
            ("clock_skew", &q.clock_skew),
        ] {
            if !v.is_empty() {
                qm.insert(k.into(), idx(v));
            }
        }
        m.insert("quality".into(), Value::Object(qm));
    }
    if let Some(money) = &o.money {
        let d = |x: Decimal| Value::from(x.to_string());
        let mut mm = Map::new();
        mm.insert("price_pnl".into(), d(money.price_pnl));
        mm.insert("commission".into(), d(money.commission));
        mm.insert("swap".into(), d(money.swap));
        mm.insert("total_pnl".into(), d(money.total_pnl));
        mm.insert("planned_risk_budget".into(), d(money.planned_risk_budget));
        mm.insert("planned_risk_at_fill".into(), d(money.planned_risk_at_fill));
        mm.insert("R".into(), d(money.r));
        mm.insert("R_budget".into(), d(money.r_budget));
        mm.insert("R_at_fill".into(), opt(money.r_at_fill, d));
        mm.insert(
            "actual_simulated_risk".into(),
            d(money.actual_simulated_risk),
        );
        mm.insert("spread_cost_entry".into(), d(money.spread_cost_entry));
        mm.insert(
            "slippage_points_entry".into(),
            money.slippage_points_entry.into(),
        );
        mm.insert(
            "slippage_points_exit".into(),
            money.slippage_points_exit.into(),
        );
        match &money.conversion {
            ConversionUsed::None => {
                mm.insert("conversion".into(), "none".into());
            }
            ConversionUsed::OwnPair {
                quote_t,
                side,
                rate,
            } => {
                mm.insert("conversion".into(), "own_pair".into());
                mm.insert("quote_t".into(), fmt_iso(*quote_t).into());
                mm.insert("side".into(), side.as_str().into());
                mm.insert("rate".into(), rate.to_string().into());
            }
        }
        if let Some(sw) = money.swap_detail {
            mm.insert("swap_nights".into(), sw.nights.into());
            mm.insert(
                "swap_cost_source".into(),
                match sw.source {
                    SwapSource::Observed => "observed",
                    SwapSource::Estimated => "estimated",
                }
                .into(),
            );
        }
        m.insert("money".into(), Value::Object(mm));
    }
    Value::Object(m)
}
