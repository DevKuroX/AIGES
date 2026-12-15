#!/usr/bin/env python3
"""Inventarisasi sampel BEI P0-A A1. Baca ZIP + ZIP bersarang, TXT fixed-width, DBF, XLS (strings).
Tidak mengubah data sumber. Output: inventory.json + inventory-summary.txt di folder ini."""
import zipfile, pathlib, re, json, struct, collections, hashlib, io

BASE = pathlib.Path(__file__).parent
OUT_JSON = BASE / "inventory.json"
OUT_TXT = BASE / "inventory-summary.txt"

def sha256(p): return hashlib.sha256(pathlib.Path(p).read_bytes()).hexdigest()

def parse_dbf(data: bytes):
    if len(data) < 32: return {"error": "too small"}
    nrec = struct.unpack("<I", data[4:8])[0]
    hlen = struct.unpack("<H", data[8:10])[0]
    rlen = struct.unpack("<H", data[10:12])[0]
    fields = []
    off = 32
    while off + 32 <= len(data) and data[off] != 0x0D:
        name = data[off:off+11].split(b"\x00")[0].decode(errors="replace")
        ftype = chr(data[off+11]); flen = data[off+16]; fdec = data[off+17]
        fields.append({"name": name, "type": ftype, "len": flen, "decimals": fdec})
        off += 32
    samples = []
    for r in range(min(nrec, 3)):
        start = hlen + r * rlen
        rec = data[start:start+rlen]
        if len(rec) < rlen: break
        pos = 1; row = {}
        for f in fields:
            row[f["name"]] = rec[pos:pos+f["len"]].decode(errors="replace").strip()
            pos += f["len"]
        samples.append(row)
    # scan a date/time-ish field distinct values (first/last record)
    edge = {}
    for label, r in [("first", 0), ("last", nrec-1)]:
        if nrec == 0: break
        start = hlen + r * rlen; rec = data[start:start+rlen]; pos = 1; row = {}
        for f in fields:
            row[f["name"]] = rec[pos:pos+f["len"]].decode(errors="replace").strip(); pos += f["len"]
        edge[label] = row
    return {"records": nrec, "header_len": hlen, "record_len": rlen,
            "fields": fields, "sample_rows": samples, "edge_rows": edge,
            "last_update_yy_mm_dd": list(data[1:4])}

def analyze_txt(data: bytes):
    text = data.decode(errors="replace")
    lines = text.splitlines()
    nonempty = [l for l in lines if l.strip()]
    title = nonempty[:4]
    # header: line containing Code/Prev/Volume etc, else longest alpha line in first 15
    header = None
    for l in lines[:20]:
        if re.search(r"\b(Code|Prev|Volume|Stock|Broker|Index)\b", l) and len(l.strip()) > 20:
            header = l.rstrip(); break
    datarows = [l for l in lines if re.match(r"\s*\d+\s+[A-Z0-9]", l)]
    codes = []
    for l in datarows:
        m = re.match(r"\s*\d+\s+([A-Z0-9.\-]{2,12})\b", l)
        if m: codes.append(m.group(1))
    dates = re.findall(r"(?:Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday),?\s+\d{1,2}\s+\w+\s+\d{4}|\d{1,2}/\d{1,2}/\d{4}|\d{4}-\d{2}-\d{2}", text[:3000])
    return {"lines": len(lines), "nonempty_lines": len(nonempty), "title_lines": title,
            "header_line": header, "numbered_data_rows": len(datarows),
            "unique_codes_in_numbered_rows": len(set(codes)),
            "first_codes": codes[:5], "last_codes": codes[-5:],
            "dates_in_head": dates[:3],
            "sample_rows": [l.rstrip() for l in datarows[:2]],
            "tail_lines": [l.rstrip() for l in nonempty[-3:]]}

def analyze_xls(data: bytes):
    # strings printable >=4
    strs = re.findall(rb"[\x20-\x7e]{4,}", data)
    strs = [s.decode() for s in strs]
    # utf16le strings
    u = re.findall(rb"(?:[\x20-\x7e]\x00){4,}", data)
    ustrs = [s.decode("utf-16-le", errors="replace") for s in u]
    alls = strs + ustrs
    return {"magic": data[:8].hex(), "strings_sample": alls[:40], "n_strings": len(alls)}

def walk_zip(zpath, prefix):
    entries = []
    z = zipfile.ZipFile(zpath)
    for info in z.infolist():
        if info.is_dir(): continue
        data = z.read(info.filename)
        e = {"source_zip": str(zpath.name), "path": prefix + info.filename,
             "size": info.file_size, "zip_datetime": list(info.date_time),
             "ext": pathlib.Path(info.filename).suffix.lower()}
        if e["ext"] == ".zip":
            inner = zipfile.ZipFile(io.BytesIO(data))
            e["nested_entries"] = [{"path": i.filename, "size": i.file_size,
                                    "zip_datetime": list(i.date_time)} for i in inner.infolist() if not i.is_dir()]
            for i in inner.infolist():
                if i.is_dir(): continue
                idata = inner.read(i.filename)
                ie = {"source_zip": str(zpath.name), "path": prefix + info.filename + "!" + i.filename,
                      "size": i.file_size, "zip_datetime": list(i.date_time),
                      "ext": pathlib.Path(i.filename).suffix.lower()}
                if ie["ext"] == ".dbf": ie["dbf"] = parse_dbf(idata)
                elif ie["ext"] in (".txt",): ie["txt"] = analyze_txt(idata)
                elif ie["ext"] in (".xls", ".xlsx"): ie["xls"] = analyze_xls(idata)
                entries.append(ie)
        elif e["ext"] == ".txt":
            e["txt"] = analyze_txt(data)
        elif e["ext"] == ".dbf":
            e["dbf"] = parse_dbf(data)
        entries.append(e)
    return entries

result = {"access_date": "2026-12-15",
          "note": "Direct idx.co.id = Cloudflare 403 dari VM; file diambil dari snapshot Wayback Machine 2025-06-20 atas URL resmi yang sama.",
          "zips": [], "entries": []}
for name, url, snap in [
    ("idx-equity-eod.zip", "https://www.idx.co.id/media/8422/idx-equity-eod.zip", "20250620002635"),
    ("idx-equity-eod-professional.zip", "https://www.idx.co.id/media/9655/idx-equity-eod-professional.zip", "20250620002653")]:
    p = BASE / name
    result["zips"].append({"file": name, "official_url": url, "wayback_snapshot": snap,
                           "size": p.stat().st_size, "sha256": sha256(p)})
    result["entries"] += walk_zip(p, name + "!")

# keyword scan corporate action in titles/headers/field names
kw = re.compile(r"dividend|split|right|warrant|corporate|cum|ex[- ]|bonus|merger|delist|isin", re.I)
hits = []
for e in result["entries"]:
    blob = e["path"] + " " + json.dumps(e.get("txt", {}).get("title_lines", [])) + " " + \
           json.dumps([f["name"] for f in e.get("dbf", {}).get("fields", [])])
    if kw.search(blob): hits.append(e["path"])
result["corporate_action_keyword_hits_in_path_title_fields"] = hits

OUT_JSON.write_text(json.dumps(result, indent=1, ensure_ascii=False))

lines = []
for z in result["zips"]:
    lines.append(f"ZIP {z['file']} size={z['size']} sha256={z['sha256']} url={z['official_url']} wayback={z['wayback_snapshot']}")
lines.append(f"total entries (incl nested): {len(result['entries'])}")
for e in result["entries"]:
    s = f"{e['path']} | {e['size']} B"
    if "txt" in e:
        t = e["txt"]; s += f" | lines={t['lines']} numbered_rows={t['numbered_data_rows']} uniq_codes={t['unique_codes_in_numbered_rows']} dates={t['dates_in_head']} title={t['title_lines'][:2]} header={t['header_line']}"
    if "dbf" in e:
        d = e["dbf"]; s += f" | DBF records={d['records']} fields={[f['name']+':'+f['type']+str(f['len']) for f in d['fields']]} sample={d['sample_rows'][:1]} last={d['edge_rows'].get('last')}"
    if "xls" in e:
        s += f" | XLS strings={e['xls']['strings_sample'][:15]}"
    lines.append(s)
lines.append("CA keyword hits: " + json.dumps(hits))
OUT_TXT.write_text("\n".join(lines))
print("\n".join(lines[:5])); print("... entries", len(result["entries"]))
print("wrote", OUT_JSON, OUT_TXT)
