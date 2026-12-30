//! Strict reader for `tests/saksi_reference/fixtures` and a writer of outcomes in the
//! `expected/` layout. Unknown keys fail: a fixture the model does not understand is never
//! silently skipped.
#![allow(dead_code)]

use std::path::PathBuf;
use std::str::FromStr;

use aiges_saksi_stats::fill::{
    Bar, ConversionSource, ConversionUsed, ExitEvent, FillDirection, FillInput, FillInstrument,
    FillOutcome, FillParams, FillSignal, Interval, PriceInput, QualityParams, Quote, SwapProfile,
    SwapSource,
};
use rust_decimal::Decimal;
use serde_json::{Map, Value};

pub fn reference_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/saksi_reference")
}

#[derive(Clone, Debug)]
pub struct Fixture {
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
    pub has_exit_events: bool,
    pub lockouts: Vec<Interval>,
    pub cancel_confirmed: bool,
    pub conversion: Option<ConversionSource>,
}

impl Fixture {
    pub fn input(&self) -> FillInput<'_> {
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

pub fn iso(v: &Value) -> R<i64> {
    let t = s(v)?;
    chrono::DateTime::parse_from_rfc3339(&t)
        .map(|d| d.timestamp_millis())
        .map_err(|e| format!("bad time {t}: {e}"))
}

pub fn fmt_iso(t: i64) -> String {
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

pub fn parse_fixture(v: &Value) -> R<Fixture> {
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
        tick_points: 1,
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
        ],
    )?;
    let opt_i = |k: &str| pm.get(k).map(i).transpose();
    let params = FillParams {
        version: "saksi-reference-fixture-v1".into(),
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
    let quotes = list(top, "ticks", |v| {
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
    })?;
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
    Ok(Fixture {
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
pub fn to_reference_json(o: &FillOutcome, has_exit_events: bool) -> Value {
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

pub fn load(id: &str) -> (Fixture, Value) {
    let dir = reference_dir();
    let read = |p: PathBuf| -> Value {
        let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    let fx = read(dir.join("fixtures").join(format!("{id}.json")));
    let ex = read(dir.join("expected").join(format!("{id}.json")));
    let f = parse_fixture(&fx).unwrap_or_else(|e| panic!("{id}: unsupported fixture: {e}"));
    assert_eq!(f.id, id, "fixture id does not match its file name");
    (f, ex)
}
