#!/usr/bin/env python3
"""P0A-14: independent count from .atks + SQLite (mode=ro). No prices are printed.

Usage: hitung.py <data_dir> [--cuts <putus.log>] [--json out.json]
"""
import hashlib, json, os, sqlite3, struct, sys, zlib
from datetime import datetime, timezone

HDR = 68


def unzz(u):
    return (u >> 1) ^ -(u & 1)


def varint(raw, pos):
    u = 0
    shift = 0
    while True:
        b = raw[pos]
        pos += 1
        u |= (b & 0x7F) << shift
        if b < 0x80:
            return unzz(u), pos
        shift += 7


def decode_v2(comp, n):
    raw = zlib.decompress(comp)
    bl = (n + 7) // 8
    bm = raw[:bl]
    pos = bl
    out = []
    prx = pev = pbid = 0
    for i in range(n):
        d, pos = varint(raw, pos)
        rx = prx + d
        prx = rx
        ev = None
        if bm[i // 8] & (1 << (i % 8)):
            d, pos = varint(raw, pos)
            ev = pev + d
            pev = ev
        d, pos = varint(raw, pos)
        sp, pos = varint(raw, pos)
        bid = pbid + d
        pbid = bid
        out.append((rx, ev, bid, bid + sp))
    if pos != len(raw):
        raise ValueError("trailing bytes")
    return out


def sha_v2(ticks):
    h = hashlib.sha256()
    for rx, ev, bid, ask in ticks:
        h.update(struct.pack("<q", rx))
        if ev is None:
            h.update(b"\x00" + struct.pack("<q", 0))
        else:
            h.update(b"\x01" + struct.pack("<q", ev))
        h.update(struct.pack("<q", bid))
        h.update(struct.pack("<q", ask))
    return h.digest()


def read_atks(path):
    b = open(path, "rb").read()
    pos = 0
    frames = []
    ticks = []
    tail = None
    prev_seq = None
    while pos < len(b):
        if pos + HDR > len(b):
            tail = f"short header at {pos} ({len(b)-pos} bytes)"
            break
        magic = b[pos:pos + 4]
        if magic != b"ATK2":
            tail = f"bad magic at {pos}"
            break
        seq, n = struct.unpack_from("<QI", b, pos + 4)
        mn, mx = struct.unpack_from("<qq", b, pos + 16)
        plen, = struct.unpack_from("<I", b, pos + 32)
        sha = b[pos + 36:pos + 68]
        if prev_seq is not None and seq <= prev_seq:
            tail = f"seq not increasing at {pos}"
            break
        if pos + HDR + plen > len(b):
            tail = f"truncated payload at {pos}"
            break
        try:
            t = decode_v2(b[pos + HDR:pos + HDR + plen], n)
        except Exception as e:  # noqa
            tail = f"decode error at {pos}: {e}"
            break
        if sha_v2(t) != sha:
            tail = f"sha mismatch at {pos}"
            break
        if t and (min(x[0] for x in t) != mn or max(x[0] for x in t) != mx):
            tail = f"min/max header mismatch at {pos}"
            break
        frames.append((seq, pos, HDR + plen, n, mn, mx, sha.hex()))
        ticks.extend(t)
        prev_seq = seq
        pos += HDR + plen
    return frames, ticks, tail, len(b)


def iso(us):
    return datetime.fromtimestamp(us / 1e6, tz=timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def parse_utc(s):
    return datetime.fromisoformat(s.replace("Z", "+00:00"))


def main():
    d = sys.argv[1]
    cuts_path = None
    out_json = None
    a = sys.argv[2:]
    while a:
        if a[0] == "--cuts":
            cuts_path = a[1]; a = a[2:]
        elif a[0] == "--json":
            out_json = a[1]; a = a[2:]
        else:
            raise SystemExit("bad arg " + a[0])
    db = sqlite3.connect(f"file:{os.path.join(d, 'aiges.sqlite')}?mode=ro", uri=True)
    res = {"data_dir": d}
    segs = db.execute("SELECT segment_id, instrument, file_name, min_ts_us, max_ts_us, record_count, frame_count, status, format_version FROM tick_segments ORDER BY min_ts_us").fetchall()
    allticks = []
    seginfo = []
    for sid, inst, fn, mn, mx, rc, fc, st, fv in segs:
        p = os.path.join(d, "ticks", fn)
        frames, ticks, tail, size = read_atks(p)
        idx_frames = db.execute("SELECT seq_no, file_offset, byte_len, record_count, sha256_hex FROM tick_frames WHERE segment_id=? ORDER BY seq_no", (sid,)).fetchall()
        idx_match = [(f[0], f[1], f[2], f[3], f[6]) for f in frames] == [tuple(x) for x in idx_frames]
        rx = [t[0] for t in ticks]
        seginfo.append({
            "segment_id": sid, "instrument": inst, "file": fn, "status": st, "format_version": fv,
            "file_bytes": size, "file_sha256": hashlib.sha256(open(p, "rb").read()).hexdigest(),
            "index_record_count": rc, "index_frame_count": fc,
            "decoded_ticks": len(ticks), "decoded_frames": len(frames), "tail_problem": tail,
            "index_frames_match_file": idx_match,
            "receive_ts_monotonic_nondecreasing": all(rx[i] <= rx[i + 1] for i in range(len(rx) - 1)),
            "first_rx": iso(rx[0]) if rx else None, "last_rx": iso(rx[-1]) if rx else None,
            "event_ts_missing": sum(1 for t in ticks if t[1] is None),
            "ask_lt_bid": sum(1 for t in ticks if t[3] < t[2]),
        })
        allticks.extend((inst, *t) for t in ticks)
    res["segments"] = seginfo
    allticks.sort(key=lambda t: t[1])
    res["ticks_total"] = len(allticks)
    rx = [t[1] for t in allticks]
    if rx:
        gaps = sorted(((rx[i + 1] - rx[i], rx[i], rx[i + 1]) for i in range(len(rx) - 1)), reverse=True)[:8]
        res["largest_receive_gaps"] = [{"sec": g[0] / 1e6, "from": iso(g[1]), "to": iso(g[2])} for g in gaps]
        per_min = {}
        for r in rx:
            per_min[r // 60_000_000] = per_min.get(r // 60_000_000, 0) + 1
        vals = sorted(per_min.values())
        res["ticks_per_minute"] = {"minutes": len(vals), "min": vals[0], "median": vals[len(vals) // 2], "max": vals[-1]}
        lag = sorted((t[1] - t[2]) / 1e3 for t in allticks if t[2] is not None)
        if lag:
            res["receive_minus_event_ms"] = {"p50": lag[len(lag) // 2], "p99": lag[int(len(lag) * 0.99)], "max": lag[-1], "min": lag[0]}
        dup = len(rx) - len(set((t[1], t[2], t[3], t[4]) for t in allticks))
        res["exact_duplicate_ticks"] = dup
    res["rejections_by_reason"] = dict(db.execute("SELECT reason, COUNT(*) FROM tick_rejections GROUP BY reason").fetchall())
    res["gap_events"] = [dict(zip(["id", "instrument", "event_kind", "start_utc", "end_utc", "reason", "recorded_at"], r))
                         for r in db.execute("SELECT id, instrument, event_kind, start_utc, end_utc, reason, recorded_at FROM tick_gap_events ORDER BY id").fetchall()]
    for g in res["gap_events"]:
        g["duration_sec"] = (parse_utc(g["end_utc"]) - parse_utc(g["start_utc"])).total_seconds()
    if cuts_path:
        cuts = []
        for line in open(cuts_path):
            j = json.loads(line)
            cuts.append(j)
        res["cuts"] = []
        pairs = {}
        for c in cuts:
            pairs.setdefault(c["cut"], {})[c["step"]] = c
        for name, st in pairs.items():
            down_before = parse_utc(st["down_before"]["utc"]).timestamp() * 1e6
            down_after = parse_utc(st["down_after"]["utc"]).timestamp() * 1e6
            up_before = parse_utc(st["up_before"]["utc"]).timestamp() * 1e6
            up_after = parse_utc(st["up_after"]["utc"]).timestamp() * 1e6
            inside = [t for t in allticks if down_after <= t[1] <= up_before]
            before = [t for t in allticks if t[1] < down_before]
            after = [t for t in allticks if t[1] > up_after]
            ev_in_cut_after = [t for t in after if t[2] is not None and down_after <= t[2] <= up_before]
            res["cuts"].append({
                "cut": name,
                "down_before": st["down_before"]["utc"], "down_after": st["down_after"]["utc"],
                "up_before": st["up_before"]["utc"], "up_after": st["up_after"]["utc"],
                "ticks_with_receive_ts_inside_cut": len(inside),
                "last_tick_before": iso(before[-1][1]) if before else None,
                "first_tick_after": iso(after[0][1]) if after else None,
                "ticks_after_restore_with_event_ts_inside_cut": len(ev_in_cut_after),
            })
    js = json.dumps(res, indent=1)
    print(js)
    if out_json:
        open(out_json, "w").write(js)


if __name__ == "__main__":
    main()
