//! PoC-06 preparation: compares two ways to reach an MT5 terminal, READ-ONLY.
//!
//! A `ea`     : Rust listens on loopback TCP, a client (MQL5 EA, or the stub) connects.
//! B `python` : Rust spawns `mt5_worker.py`, newline JSON over stdin/stdout.
//!
//! Same protocol, same operations, same harness. There is no order operation; unknown
//! operations are refused by every peer. `--stub` replaces the terminal with generated data
//! and measures the transport only: stub numbers are NOT MT5 latency.
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

const READ_TIMEOUT: Duration = Duration::from_secs(10);

enum Link {
    Tcp {
        child: Option<Child>,
        r: BufReader<TcpStream>,
        w: TcpStream,
    },
    Pipe {
        child: Child,
        r: BufReader<ChildStdout>,
        w: ChildStdin,
    },
}

struct Bridge {
    link: Link,
    next_id: u64,
}

fn proto(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

impl Bridge {
    fn call(&mut self, op: &str, args: Value) -> io::Result<(Value, usize)> {
        self.next_id += 1;
        let id = self.next_id;
        let mut line = json!({"id": id, "op": op, "args": args}).to_string();
        line.push('\n');
        let mut buf = String::new();
        let n = match &mut self.link {
            Link::Tcp { r, w, .. } => {
                w.write_all(line.as_bytes())?;
                r.read_line(&mut buf)?
            }
            Link::Pipe { r, w, .. } => {
                w.write_all(line.as_bytes())?;
                w.flush()?;
                r.read_line(&mut buf)?
            }
        };
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "peer closed"));
        }
        let v: Value = serde_json::from_str(&buf).map_err(|e| proto(e.to_string()))?;
        if v["id"].as_u64() != Some(id) {
            return Err(proto("response id mismatch"));
        }
        if v["ok"].as_bool() != Some(true) {
            return Err(proto(format!("peer refused: {}", v["error"])));
        }
        Ok((v["data"].clone(), n))
    }
    fn child(&mut self) -> Option<&mut Child> {
        match &mut self.link {
            Link::Tcp { child, .. } => child.as_mut(),
            Link::Pipe { child, .. } => Some(child),
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if let Some(c) = self.child() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[derive(Clone)]
struct Opts {
    mode: String,
    stub: bool,
    python: String,
    worker: String,
    port: u16,
    symbol: String,
    n: usize,
    bars: usize,
    instances: usize,
}

fn connect(o: &Opts) -> io::Result<Bridge> {
    let mut b = if o.mode == "ea" {
        let port = if o.stub { 0 } else { o.port };
        let l = TcpListener::bind(("127.0.0.1", port))?;
        let child = if o.stub {
            let p = l.local_addr()?.port().to_string();
            Some(
                Command::new(std::env::current_exe()?)
                    .args(["stub-ea", &p])
                    .spawn()?,
            )
        } else {
            eprintln!("waiting for AigesBridgeProbe EA on 127.0.0.1:{port} ...");
            None
        };
        let (s, _) = l.accept()?;
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(READ_TIMEOUT))?;
        Bridge {
            link: Link::Tcp {
                child,
                r: BufReader::new(s.try_clone()?),
                w: s,
            },
            next_id: 0,
        }
    } else {
        let mut c = Command::new(&o.python);
        c.arg("-I").arg("-u").arg(&o.worker);
        if o.stub {
            c.arg("--stub");
        }
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let w = child.stdin.take().ok_or_else(|| proto("no stdin"))?;
        let r = BufReader::new(child.stdout.take().ok_or_else(|| proto("no stdout"))?);
        Bridge {
            link: Link::Pipe { child, r, w },
            next_id: 0,
        }
    };
    b.call("ping", json!({}))?;
    Ok(b)
}

/// Deterministic bars shared (by formula) with the Python stub.
fn stub_bars(count: u64) -> Value {
    (0..count)
        .map(|i| {
            let o = 110_000 + (i * 37) % 500;
            json!({"time": 1_700_000_000 + i * 3600, "open": o, "high": o + 40, "low": o - 35,
                   "close": o + 5, "tick_volume": 1000 + i % 300, "spread": 8})
        })
        .collect()
}

fn answer(req: &Value) -> Value {
    let id = &req["id"];
    match req["op"].as_str() {
        Some("ping") => json!({"id": id, "ok": true, "data": {}}),
        Some("tick") => json!({"id": id, "ok": true,
            "data": {"symbol": req["args"]["symbol"], "bid": 110000, "ask": 110008, "digits": 5}}),
        Some("bars") => match req["args"]["count"].as_u64() {
            Some(c) if (1..=50_000).contains(&c) => {
                json!({"id": id, "ok": true, "data": stub_bars(c)})
            }
            _ => json!({"id": id, "ok": false, "error": "bad count"}),
        },
        _ => json!({"id": id, "ok": false, "error": "operation not allowed"}),
    }
}

fn stub_ea(port: u16) -> io::Result<()> {
    let s = TcpStream::connect(("127.0.0.1", port))?;
    s.set_nodelay(true)?;
    let mut w = s.try_clone()?;
    for line in BufReader::new(s).lines() {
        let req = serde_json::from_str(&line?).unwrap_or(Value::Null);
        w.write_all((answer(&req).to_string() + "\n").as_bytes())?;
    }
    Ok(())
}

fn pct(sorted: &[f64], p: f64) -> f64 {
    sorted[((sorted.len() as f64 * p).ceil() as usize).clamp(1, sorted.len()) - 1]
}

fn rtt(b: &mut Bridge, op: &str, args: Value, n: usize) -> io::Result<Value> {
    let mut us = Vec::with_capacity(n);
    for _ in 0..n {
        let t = Instant::now();
        b.call(op, args.clone())?;
        us.push(t.elapsed().as_secs_f64() * 1e6);
    }
    us.sort_by(f64::total_cmp);
    let r = |x: f64| (x * 10.0).round() / 10.0;
    Ok(
        json!({"n": n, "p50_us": r(pct(&us, 0.50)), "p95_us": r(pct(&us, 0.95)),
              "p99_us": r(pct(&us, 0.99)), "max_us": r(us[n - 1])}),
    )
}

/// Linux only: (resident KiB, user+system CPU ticks). `None` elsewhere = not measured.
fn proc_stats(pid: u32) -> Option<(u64, u64)> {
    let st = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let rss = st
        .lines()
        .find(|l| l.starts_with("VmRSS:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let f: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    Some((
        rss,
        f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?,
    ))
}

fn bench(o: &Opts) -> io::Result<Value> {
    let mut starts = Vec::new();
    for _ in 0..if o.stub { 10 } else { 1 } {
        let t = Instant::now();
        drop(connect(o)?);
        starts.push((t.elapsed().as_secs_f64() * 1e4).round() / 10.0);
    }
    let mut b = connect(o)?;
    let warm = o.n / 10 + 1;
    rtt(&mut b, "ping", json!({}), warm)?;
    let ping = rtt(&mut b, "ping", json!({}), o.n)?;
    let tick = rtt(&mut b, "tick", json!({"symbol": o.symbol}), o.n)?;

    let rounds = 50;
    let (mut got, mut bytes) = (0usize, 0usize);
    let t = Instant::now();
    for _ in 0..rounds {
        let (d, sz) = b.call("bars", json!({"symbol": o.symbol, "count": o.bars}))?;
        let k = d.as_array().map_or(0, Vec::len);
        if k != o.bars {
            return Err(proto(format!("asked {} bars, got {k}", o.bars)));
        }
        got += k;
        bytes += sz;
    }
    let secs = t.elapsed().as_secs_f64();
    let refused = b.call("order_send", json!({})).is_err();
    let mem = b.child().map(|c| c.id()).and_then(proc_stats);

    // Peer dies: how fast is it noticed, and how fast does a new peer answer?
    let recovery = if o.stub {
        if let Some(c) = b.child() {
            c.kill()?;
            c.wait()?;
        }
        let t = Instant::now();
        let noticed = b.call("ping", json!({})).is_err();
        let detect = t.elapsed().as_secs_f64() * 1e3;
        drop(b);
        let t = Instant::now();
        let mut again = connect(o)?;
        again.call("tick", json!({"symbol": o.symbol}))?;
        json!({"death_reported_as_error": noticed, "detect_ms": detect,
               "respawn_to_first_tick_ms": t.elapsed().as_secs_f64() * 1e3})
    } else {
        json!("NOT RUN: close the terminal by hand")
    };

    // Several peers at once, one thread each.
    let hs: Vec<_> = (0..if o.stub { o.instances } else { 0 })
        .map(|_| {
            let o = o.clone();
            std::thread::spawn(move || -> io::Result<Value> {
                rtt(&mut connect(&o)?, "tick", json!({"symbol": o.symbol}), o.n)
            })
        })
        .collect();
    let mut multi = Vec::new();
    for h in hs {
        multi.push(h.join().map_err(|_| proto("worker thread panicked"))??);
    }
    Ok(json!({
        "mode": o.mode, "stub": o.stub, "os": std::env::consts::OS,
        "startup_ms": starts, "ping": ping, "tick": tick,
        "bars": {"per_request": o.bars, "total": got, "bars_per_s": (got as f64 / secs).round(),
                 "bytes_per_bar": bytes / got},
        "order_op_refused": refused,
        "peer_rss_kib": mem.map(|m| m.0), "peer_cpu_ticks": mem.map(|m| m.1),
        "recovery": recovery, "concurrent": multi,
    }))
}

fn main() -> io::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str, d: &str| -> String {
        a.iter()
            .position(|x| x == k)
            .and_then(|i| a.get(i + 1))
            .cloned()
            .unwrap_or_else(|| d.into())
    };
    let num = |k: &str, d: &str| {
        get(k, d)
            .parse::<usize>()
            .map_err(|e| proto(format!("{k}: {e}")))
    };
    match a.first().map(String::as_str) {
        Some("stub-ea") => stub_ea(
            a.get(1)
                .and_then(|p| p.parse().ok())
                .ok_or_else(|| proto("port"))?,
        ),
        Some(m @ ("ea" | "python")) => {
            let o = Opts {
                mode: m.into(),
                stub: a.iter().any(|x| x == "--stub"),
                python: get("--python", if cfg!(windows) { "python" } else { "python3" }),
                worker: get("--worker", "mt5_worker.py"),
                port: u16::try_from(num("--port", "18765")?).map_err(|e| proto(e.to_string()))?,
                symbol: get("--symbol", "EURUSD"),
                n: num("--n", "5000")?.max(1),
                bars: num("--bars", "1000")?.max(1),
                instances: num("--instances", "3")?,
            };
            let out = serde_json::to_string_pretty(&bench(&o)?)?;
            match get("--out", "").as_str() {
                "" => println!("{out}"),
                p => std::fs::write(p, out + "\n")?,
            }
            Ok(())
        }
        _ => Err(proto(
            "usage: ea|python [--stub] [--symbol S] [--n N] [--bars N] [--instances N] [--out F]",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_read_operations_are_answered() {
        for op in ["order_send", "OrderSend", "login", "", "positions_close"] {
            assert_eq!(answer(&json!({"id": 1, "op": op}))["ok"], false, "{op}");
        }
        assert_eq!(answer(&json!({"id": 1, "op": "ping"}))["ok"], true);
        assert_eq!(
            answer(&json!({"id": 1, "op": "bars", "args": {"count": 0}}))["ok"],
            false
        );
    }
    #[test]
    fn percentile_uses_nearest_rank() {
        let v: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(
            (pct(&v, 0.5), pct(&v, 0.95), pct(&v, 0.99)),
            (50.0, 95.0, 99.0)
        );
        assert_eq!(pct(&[7.0], 0.99), 7.0);
    }
}
