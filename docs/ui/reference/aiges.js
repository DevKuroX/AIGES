/* Fitur AIGES di atas terminal OpenTick. Semua data di sini dihitung dari harga simulasi di browser.
   Setiap panel menyebut kontrak datanya di komentar "SUMBER": di aplikasi asli diganti Engine API. */
'use strict';
const AIGES = (() => {
let H = null; const $ = (id) => document.getElementById(id);
const FEES = { 1: 0.0003, 2: 0.0001, 3: 0.0001, 4: 0.0003, 5: 0.0002 };
// SUMBER: config/master_rules.tier1_exploratory_v0_2.toml
const RULES = { trade: 0.01, combined: 0.06, soft: 0.03, hard: 0.05, margin: 0.30, lev: 10, rr: 1.5, stress: 2 };

// ---------- aturan bot ----------
const ema = (v, n) => { const k = 2 / (n + 1), o = [v[0]]; for (let i = 1; i < v.length; i++) o.push(v[i] * k + o[i - 1] * (1 - k)); return o; };
const sma = (v, n) => { let s = 0; return v.map((x, i) => { s += x; if (i >= n) s -= v[i - n]; return i >= n - 1 ? s / n : NaN; }); };
const sd = (v, n, m) => v.map((x, i) => { if (i < n - 1) return NaN; let s = 0; for (let j = i - n + 1; j <= i; j++) s += (v[j] - m[i]) ** 2; return Math.sqrt(s / n); });
const rsi = (v, n) => { let g = 0, l = 0; return v.map((x, i) => { if (!i) return 50; const d = x - v[i - 1], a = Math.max(d, 0), b = Math.max(-d, 0); if (i <= n) { g += a / n; l += b / n; } else { g = (g * (n - 1) + a) / n; l = (l * (n - 1) + b) / n; } return l ? 100 - 100 / (1 + g / l) : 100; }); };
const atr = (b, n) => { let a = 0; return b.map((x, i) => { const t = i ? Math.max(x.h - x.l, Math.abs(x.h - b[i - 1].c), Math.abs(x.l - b[i - 1].c)) : x.h - x.l; a = i < n ? (a * i + t) / (i + 1) : (a * (n - 1) + t) / n; return a; }); };
const clamp = (v) => Math.max(0, Math.min(1, v || 0));
const BOTS = [
  { id: 'B01', name: 'EMA Cross Bot', type: 'Trend', sym: 2, tf: '1h', order: 'Market', how: 'Masuk saat EMA 12 memotong EMA 28. Keluar saat berbalik.', entry: 'Market saat EMA 12 memotong EMA 28.', exit: 'Market saat potongan berbalik, atau kena stop loss.', wait: 'Menunggu dua garis berpotongan',
    code: 'fast, slow = ema(12), ema(28)\nif crossed(fast, slow):   enter(market, stop = 2 * atr(14))\nif crossed_back(fast, slow):   exit(market)',
    sig(b, c) { const f = ema(c, 12), s = ema(c, 28), a = atr(b, 14); return { warm: 30, go: (i) => f[i] > s[i] && f[i - 1] <= s[i - 1] ? 1 : f[i] < s[i] && f[i - 1] >= s[i - 1] ? -1 : 0, out: (i, d) => d > 0 ? f[i] < s[i] : f[i] > s[i], near: (i) => clamp(1 - Math.abs(f[i] - s[i]) / a[i] / 1.5), lines: [f, s] }; } },
  { id: 'B02', name: 'Bollinger Bounce Bot', type: 'Reversion', sym: 2, tf: '15m', order: 'Limit', how: 'Beli di pita bawah Bollinger, jual kembali di garis tengah.', entry: 'Limit di pita bawah atau atas (20, 2 simpangan baku).', exit: 'Limit di garis tengah, atau kena stop loss.', wait: 'Menunggu harga sampai ke tepi pita',
    code: 'mid, lower, upper = bollinger(20, 2.0)\nif close < lower:   enter(long, limit = lower)\nif close > upper:   enter(short, limit = upper)\nif touches(mid):   exit(limit = mid)',
    sig(b, c) { const m = sma(c, 20), s = sd(c, 20, m); return { warm: 22, go: (i) => c[i] < m[i] - 2 * s[i] ? 1 : c[i] > m[i] + 2 * s[i] ? -1 : 0, out: (i, d) => d > 0 ? c[i] >= m[i] : c[i] <= m[i], near: (i) => clamp(Math.abs(c[i] - m[i]) / (2 * s[i])), lines: [m.map((x, i) => x + 2 * s[i]), m.map((x, i) => x - 2 * s[i])] }; } },
  { id: 'B03', name: 'MACD Momentum Bot', type: 'Trend', sym: 3, tf: '1h', order: 'Market', how: 'Masuk saat histogram MACD berganti tanda. Keluar saat momentum habis.', entry: 'Market saat histogram MACD (12, 26, 9) berganti tanda.', exit: 'Market saat histogram berbalik, atau kena stop loss.', wait: 'Menunggu momentum berbalik',
    code: 'hist = macd(12, 26, 9).histogram\nif flips(hist):   enter(market, stop = 2 * atr(14))\nif flips_back(hist):   exit(market)',
    sig(b, c) { const f = ema(c, 12), s = ema(c, 26), md = f.map((x, i) => x - s[i]), g = ema(md, 9), h = md.map((x, i) => x - g[i]), a = atr(b, 14); return { warm: 35, go: (i) => h[i] > 0 && h[i - 1] <= 0 ? 1 : h[i] < 0 && h[i - 1] >= 0 ? -1 : 0, out: (i, d) => d > 0 ? h[i] < 0 : h[i] > 0, near: (i) => clamp(1 - Math.abs(h[i]) / a[i] / 0.35), lines: [f, s] }; } },
  { id: 'B04', name: 'Donchian Breakout Bot', type: 'Breakout', sym: 1, tf: '30m', order: 'Stop', how: 'Masuk saat harga menembus puncak atau dasar 40 candle terakhir.', entry: 'Stop order di puncak atau dasar 40 candle.', exit: 'Market saat harga kembali melewati EMA 20, atau kena stop loss.', wait: 'Menunggu harga menembus batas',
    code: 'hi, lo = highest(40), lowest(40)\nif close > hi:   enter(long, stop_order = hi)\nif close < lo:   enter(short, stop_order = lo)\nif crosses(ema(20)):   exit(market)',
    sig(b, c) { const n = 40, up = b.map((_, i) => { let m = -Infinity; for (let j = Math.max(0, i - n); j < i; j++) m = Math.max(m, b[j].h); return m; }), dn = b.map((_, i) => { let m = Infinity; for (let j = Math.max(0, i - n); j < i; j++) m = Math.min(m, b[j].l); return m; }), md = ema(c, 20); return { warm: 45, go: (i) => c[i] > up[i] ? 1 : c[i] < dn[i] ? -1 : 0, out: (i, d) => d > 0 ? c[i] < md[i] : c[i] > md[i], near: (i) => clamp(Math.abs(c[i] - (up[i] + dn[i]) / 2) / ((up[i] - dn[i]) / 2)), lines: [up, dn] }; } },
  { id: 'B05', name: 'RSI Reversal Bot', type: 'Reversion', sym: 5, tf: '15m', order: 'Limit', how: 'Beli saat RSI di bawah 27, jual saat di atas 73. Keluar saat normal.', entry: 'Limit saat RSI 14 di bawah 27 atau di atas 73.', exit: 'Limit saat RSI kembali ke tengah, atau kena stop loss.', wait: 'Menunggu RSI menyentuh batas',
    code: 'r = rsi(14)\nif r < 27:   enter(long, limit = close)\nif r > 73:   enter(short, limit = close)\nif back_to_middle(r):   exit(limit = close)',
    sig(b, c) { const r = rsi(c, 14); return { warm: 20, go: (i) => r[i] < 27 ? 1 : r[i] > 73 ? -1 : 0, out: (i, d) => d > 0 ? r[i] > 52 : r[i] < 48, near: (i) => clamp(Math.abs(r[i] - 50) / 23), lines: [] }; } },
  { id: 'B06', name: 'Trailing Stop Bot', type: 'Trend', sym: 3, tf: '30m', order: 'Market + Stop', trail: 3, how: 'Masuk searah tren EMA 50, lalu stop loss mengikuti harga.', entry: 'Market saat harga melewati EMA 50.', exit: 'Stop loss yang bergeser mengikuti harga, jarak 3 ATR.', wait: 'Menunggu harga melewati EMA 50',
    code: 'if crosses(close, ema(50)):   enter(market)\nstop = best(stop, close - 3 * atr(14))\nif touches(stop):   exit(stop)',
    sig(b, c) { const s = ema(c, 50), a = atr(b, 14); return { warm: 55, go: (i) => c[i] > s[i] && c[i - 1] <= s[i - 1] ? 1 : c[i] < s[i] && c[i - 1] >= s[i - 1] ? -1 : 0, out: () => false, near: (i) => clamp(1 - Math.abs(c[i] - s[i]) / a[i] / 2.5), lines: [s] }; } },
];
const TYPE = { Trend: '--blue', Reversion: '--purple', Breakout: '--orange' };
const bot = (id) => BOTS.find((b) => b.id === id);
// Bar demi bar. Risiko 1% modal per posisi, stop 2 ATR, biaya di dua sisi. Entry baru berhenti sesudah stopNew.
function run(B, bars, stopNew) {
  const c = bars.map((x) => x.c), g = B.sig(bars, c), a = atr(bars, 14), T = [], eq = []; let e = 1, p = null;
  const close = (i, px, why) => { const R = ((px - p.px) * p.d - (px + p.px) * FEES[B.sym] / 2) / p.r; e *= 1 + R * RULES.trade; T.push({ ...p, t1: bars[i].t, out: px, R, why }); p = null; };
  for (let i = 0; i < bars.length; i++) {
    const last = i === bars.length - 1;
    if (p) { const x = bars[i], stop = p.sl;
      if (i > p.i && (p.d > 0 ? x.l <= stop : x.h >= stop)) close(i, stop, 'Kena stop loss');
      else if (!last && g.out(i, p.d)) close(i, x.c, 'Aturan keluar terpenuhi');
      if (p && B.trail) p.sl = p.d > 0 ? Math.max(p.sl, x.c - B.trail * a[i]) : Math.min(p.sl, x.c + B.trail * a[i]); }
    if (!p && i >= g.warm && !last && !(stopNew && bars[i].t >= stopNew)) { const d = g.go(i); if (d) { const r = (B.trail || 2) * a[i]; p = { d, i, t0: bars[i].t, px: c[i], r, sl: c[i] - d * r }; } }
    eq.push(p ? e * (1 + ((c[i] - p.px) * p.d) / p.r * RULES.trade) : e);
  }
  const n = bars.length - 1; let pk = 0, dd = 0; for (const v of eq) { pk = Math.max(pk, v); dd = Math.min(dd, v / pk - 1); }
  const win = T.filter((t) => t.R > 0), sum = (l) => l.reduce((s, t) => s + t.R, 0), lose = T.filter((t) => t.R <= 0);
  return { T, eq, dd: dd * 100, ret: (eq[n] - 1) * 100, win: T.length ? win.length / T.length * 100 : 0, exp: T.length ? sum(T) / T.length : 0, pl: win.length && lose.length ? (sum(win) / win.length) / Math.abs(sum(lose) / lose.length) : 0, open: p, near: g.near(n), lines: g.lines, bars, px: c[n] };
}

// ---------- status ----------
const ST = { on: { B01: 1, B02: 1, B03: 1, B04: 1, B06: 1 }, res: {}, stop: {}, frozen: {}, q: '', type: 'All', sort: 'default', view: null, sel: 2, ev: 'B01', show: null, level: 3, kill: false, w: { disc: 1, res: 1, exe: 1 }, log: [], sig: {}, dayEq: 10000, side: 'ticket' };
const I = (id) => H.S.instruments.find((i) => i.id === id);
const now = () => Math.floor(Date.now() / 1000);
const pr = (sym, v) => H.fp(v, H.decimals(I(sym).tick));
const sg = (v, d = 1, u = '%') => { v = +(+v).toFixed(d) || 0; return (v > 0 ? '+' : '') + v.toFixed(d) + u; };
const cls = (v) => v > 0.004 ? 'up' : v < -0.004 ? 'down' : '';
const openPct = (r) => (r.px - r.open.px) * r.open.d / r.open.px * 100, openR = (r) => (r.px - r.open.px) * r.open.d / r.open.r;
const hm = (t) => new Date(t * 1000).toLocaleString('id-ID', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }).replace('.', ':');
const live = (B) => !!ST.on[B.id];
const active = (B) => live(B) && !ST.stop[B.id];
const auto = () => ST.level === 3 && !blocked() && !!ST.w.disc && BOTS.every((B) => live(B) && !ST.stop[B.id]);
const equity = () => H.S.account ? H.S.account.account.equity : 10000;
// yang menahan entry baru untuk semua bot
const blocked = () => ST.kill ? 'Kill switch aktif' : dayLoss() >= RULES.hard ? 'Batas rugi harian tercapai' : dayLoss() >= RULES.soft ? 'Rugi harian di atas 3%, entry baru ditahan' : !ST.w.res ? 'Research dimatikan' : !ST.w.exe ? 'Executor dimatikan' : ST.level === 0 ? 'Level L0: mencatat saja' : ST.level === 1 ? 'Level L1: sinyal saja' : '';
let blockT = 0;
const syncBlock = () => { const b = blocked(); if (b && !blockT) blockT = now(); if (!b) blockT = 0; };
async function calc(B) {
  syncBlock();
  if (ST.frozen[B.id]) return;
  const d = await H.S.be.candles({ symbol: B.sym, tf: B.tf, limit: { '15m': 2880, '30m': 1440, '1h': 720 }[B.tf] });
  const g = gate(B.sym).v === 'LOCKOUT' ? now() - 900 : 0, s = Math.min(ST.stop[B.id] || Infinity, blockT || Infinity, g || Infinity), was = ST.res[B.id];
  const r = ST.res[B.id] = run(B, d.candles, isFinite(s) ? s : 0);
  if (was && !was.open && r.open) log(B, `Buka ${r.open.d > 0 ? 'beli' : 'jual'}`, r.open.px);
  if (was && r.T.length > was.T.length) { const t = r.T[r.T.length - 1]; log(B, t.why, t.out, t.R); }
  if (ST.stop[B.id] && !r.open) { ST.on[B.id] = 0; ST.frozen[B.id] = 1; delete ST.stop[B.id]; paint(); }
}
const log = (B, what, px, R) => { ST.log.unshift({ t: now(), b: B.id, what, px, R }); ST.log.length = Math.min(ST.log.length, 200); activity(); };
function freeze(B, why) { const r = ST.res[B.id]; ST.on[B.id] = 0; ST.frozen[B.id] = 1; delete ST.stop[B.id]; if (r && r.open) { const p = r.open, R = openR(r); r.T.push({ ...p, t1: now(), out: r.px, R, why }); r.open = null; log(B, why, r.px, R); } else log(B, 'Bot dimatikan'); }
function start(B) { ST.on[B.id] = 1; delete ST.stop[B.id]; delete ST.frozen[B.id]; log(B, 'Bot dijalankan'); return calc(B); }
function toggle(B) {
  if (ST.kill && live(B) && ST.res[B.id] && ST.res[B.id].open) return dialog(`Tutup posisi ${B.name}?`, `Posisi ${I(B.sym).symbol} sekarang ${sg(openPct(ST.res[B.id]), 2)}. Bot tidak bisa membuka posisi baru sampai kill switch dilepas.`, [['Batal', '', null], ['Tutup sekarang', 'red', () => { freeze(B, 'Ditutup manual'); paint(); }]]);
  if (ST.kill) return H.toast('Kill switch masih aktif', 'Lepas dulu di menu Risk sebelum menjalankan bot.', 'warn');
  if (!live(B) || ST.stop[B.id]) return start(B).then(paint);
  const r = ST.res[B.id]; if (!r || !r.open) { freeze(B, 'Bot dimatikan'); return paint(); }
  dialog(`${B.name} masih memegang posisi`, `Posisi ${r.open.d > 0 ? 'beli' : 'jual'} ${I(B.sym).symbol} sekarang ${sg(openPct(r), 2)}.`, [['Batal', '', null], ['Tutup sekarang', 'red', () => { freeze(B, 'Ditutup manual'); paint(); }], ['Tunggu selesai, lalu berhenti', 'pri', () => { ST.stop[B.id] = now(); paint(); }]]);
}
function setBlock() { Promise.all(BOTS.map(calc)).then(paint); }
// Berhenti tanpa menutup posisi: posisi bot tetap dijaga stop loss (FR-RISK-04, FR-RISK-11).
const holdAll = (why) => { for (const B of BOTS) if (live(B)) { const r = ST.res[B.id]; if (r && r.open) { ST.stop[B.id] = now(); log(B, why); } else freeze(B, why); } paint(); };
const stopAll = (why) => { for (const B of BOTS) if (live(B)) freeze(B, why); paint(); };

// ---------- event gate. SUMBER: Event Gate + kalender per pasar. Jadwal di bawah adalah contoh. ----------
const T0 = now(), EV = [
  { t: T0 - 5400, n: 'Eurozone Consumer Confidence', w: 'EUR', imp: 2, s: [2] }, { t: T0 + 2520, n: 'US Retail Sales', w: 'USD', imp: 3, s: [2, 3] },
  { t: T0 + 9900, n: 'US Crude Oil Inventories', w: 'USD', imp: 1, s: [3] }, { t: T0 + 16200, n: 'FOMC Meeting Minutes', w: 'USD', imp: 3, s: [1, 2, 3, 4, 5] }, { t: T0 + 93600, n: 'Apple Earnings', w: 'AAPL', imp: 3, s: [5] },
];
function gate(sym) {
  const n = now(); let v = 'CLEAR', e = null;
  for (const x of EV) if (x.imp === 3 && x.s.includes(sym)) { const d = x.t - n; if (Math.abs(d) <= 900) return { v: 'LOCKOUT', e: x }; if (d > 0 && d <= 3600 && !e) { v = 'WARNING'; e = x; } }
  return { v, e };
}
const until = (t) => { const m = Math.round((t - now()) / 60), a = Math.abs(m), s = a < 60 ? `${a} mnt` : a < 1440 ? `${Math.floor(a / 60)} jam ${a % 60} mnt` : `${Math.round(a / 1440)} hari`; return m >= 0 ? `${s} lagi` : `${s} lalu`; };
const GC = { CLEAR: 'g', WARNING: 'o', LOCKOUT: 'r', ALLOW: 'g', REDUCE: 'o', REJECT: 'r', HALT: 'r' };
const tag = (v) => `<span class="bg ${GC[v] || ''}">${v}</span>`;

// ---------- sinyal. SUMBER: ResearchDecision + EventDecision + RiskDecision (PRD 7.10, FR-UX-01) ----------
async function read(sym) {
  if (!ST.w.res && ST.sig[sym]) return ST.sig[sym];
  const be = H.S.be, [h, m] = await Promise.all([be.candles({ symbol: sym, tf: '1h', limit: 200, sma: 20, ema: 50, rsi: 14, atr: 14 }), be.candles({ symbol: sym, tf: '15m', limit: 120, rsi: 14 })]);
  const L = (a) => a[a.length - 1].v, tick = I(sym).tick, px = (H.S.quotes[sym] || {}).last || h.candles[h.candles.length - 1].c, a = L(h.atr), s = L(h.sma), e = L(h.ema), r = L(m.rsi), cl = (v) => Math.max(-1, Math.min(1, v));
  const f = [cl((s - e) / a / 1.2), cl((r - 50) / 22), cl((px - e) / a / 2)], score = Math.round((f[0] * 0.45 + f[1] * 0.25 + f[2] * 0.3) * 100), dir = score >= 30 ? 1 : score <= -30 ? -1 : 0, k = dir || 1;
  const sl = H.snap(px - k * a * 1.5, tick), tp = H.snap(px + k * a * 3, tick), dist = Math.abs(px - sl), cost = px * FEES[sym], rr = (Math.abs(tp - px) - cost) / (dist + cost), g = gate(sym);
  const eq = equity(), qty = eq * RULES.trade / dist, used = riskOpen(), full = used + RULES.trade > RULES.combined;
  const say = [[f[0], s > e ? 'SMA 20 di atas EMA 50 (1h)' : 'SMA 20 di bawah EMA 50 (1h)'], [f[1], `RSI 15m di ${r.toFixed(0)}`], [f[2], px > e ? 'Harga di atas EMA 50 (1h)' : 'Harga di bawah EMA 50 (1h)']];
  const want = Math.sign(score) || 1;
  return ST.sig[sym] = { sym, t: now(), px, a, score, dir, sl, tp, rr, qty, cost: cost * qty, plan: eq * RULES.trade, g, risk: !dir ? '' : rr < RULES.rr ? 'REJECT' : full ? 'REJECT' : 'ALLOW', rejected: rr < RULES.rr ? `Net RR ${rr.toFixed(2)} di bawah ${RULES.rr}` : full ? 'Risiko gabungan sudah penuh' : '', say: say.map(([v, t]) => [Math.sign(v) === want && Math.abs(v) > 0.1, t]) };
}
const dec = (s) => s.dir > 0 ? 'LONG' : s.dir < 0 ? 'SHORT' : 'ABSTAIN';
const ranked = () => H.S.instruments.map((i) => ST.sig[i.id]).filter(Boolean).sort((a, b) => Math.abs(b.score) - Math.abs(a.score));
function card(s) {
  if (!s) return '<div class="empty">Menyiapkan analisis.</div>';
  const i = I(s.sym), p = (v) => pr(s.sym, v), up = s.dir > 0, D = dec(s), row = (a, b) => `<div><span>${a}</span><span>${b}</span></div>`;
  const lv = s.dir ? `<div class="lv"><i style="top:0;height:${up ? 62 : 38}%;background:${up ? '#16c7841f' : '#ea39431f'}"></i><i style="top:${up ? 62 : 38}%;bottom:0;border-top:1px solid #7d8698;background:${up ? '#ea39431f' : '#16c7841f'}"></i><span class="${up ? 'up' : 'down'}" style="top:7px"><b>${up ? 'Take profit' : 'Stop loss'}</b>${p(up ? s.tp : s.sl)}</span><span style="top:${up ? 45 : 41}%"><b>Entry</b>${p(s.px)}</span><span class="${up ? 'down' : 'up'}" style="bottom:7px"><b>${up ? 'Stop loss' : 'Take profit'}</b>${p(up ? s.sl : s.tp)}</span></div>` : '<p class="ai-note">Bukti naik dan turun masih seimbang, jadi engine memilih tidak masuk. Diam juga keputusan.</p>';
  return `<div class="sig"><div class="top"><b>${i.symbol}</b><span class="bg b">RESEARCH</span><span class="d ${D}">${D}</span></div>${lv}
  <ul class="why">${s.say.map(([y, t]) => `<li class="${y ? '' : 'no'}">${t}</li>`).join('')}</ul>
  <div class="summary mono">${row('Event Gate', tag(s.g.v))}${s.dir ? row('Risk', tag(s.risk)) + row('Net RR', s.rr.toFixed(2)) + row('Size', H.fq(round(s.qty)) + ' units') + row('Risiko rencana', `${H.fm(s.plan)} (1%)`) + row('Risiko stres', H.fm(s.plan * RULES.stress)) + row('Biaya', H.fm(s.cost)) : ''}${row('Dihitung', hm(s.t))}</div>
  ${s.g.e ? `<p class="ai-warn">${s.g.e.n}, ${until(s.g.e.t)}.</p>` : ''}${s.rejected && s.dir ? `<p class="ai-warn">${s.rejected}.</p>` : ''}
  ${s.dir ? `<div class="btns"><button class="act" data-draw="${s.sym}">Draw on chart</button><button class="act pri" data-fill="${s.sym}">Fill order ticket</button></div>` : `<button class="act" data-chart="${s.sym}" style="padding:9px">Open chart</button>`}</div>`;
}
const round = (v) => { const p = Math.pow(10, Math.floor(Math.log10(v)) - 1); return +(Math.floor(v / p) * p).toPrecision(3); };
function toChart(sym, tf) { closeView(); mobile('chart'); if (tf && H.S.tf !== tf) { H.S.tf = tf; H.store.set('tf', tf); } if (H.S.symbol !== sym) H.selectSymbol(sym); else { H.S.view.offset = 0; H.syncHeader(); H.loadCandles(); } }
function drawPlan(s) {
  toChart(s.sym, '1h'); const go = (n) => { const b = H.bars(); if (!b.length || H.S.data.tf !== '1h' || H.S.data.symbolId !== s.sym) return n && setTimeout(go, 80, n - 1);
    const t = b[b.length - 1].t, id = Date.now() + Math.random(); H.S.drawings[s.sym] = H.drawings().filter((x) => !x.ai);
    H.drawings().push({ id, ai: 1, type: s.dir > 0 ? 'long' : 'short', a: { t: t - 3600 * 6, p: s.px }, b: { t: t + 3600 * 8, p: s.px }, sl: { t, p: s.sl }, tp: { t, p: s.tp }, color: '#d7dce5' });
    H.saveDrawings(); H.S.selected = id; H.S.view.offset = -8; H.renderFloat(); H.draw(); }; go(40);
}
function fill(s) { closeView(); if (H.S.symbol !== s.sym) H.selectSymbol(s.sym); const d = H.decimals(I(s.sym).tick); H.S.side = s.dir > 0 ? 'LONG' : 'SHORT'; H.S.kind = 'MARKET'; $('tkSl').value = s.sl.toFixed(d); $('tkTp').value = s.tp.toFixed(d); $('tkQty').value = round(s.qty); H.showSide('ticket'); H.renderTicket(); mobile('order'); H.toast('Order ticket filled', 'Periksa ukuran dan stop loss, lalu kirim sendiri.'); }

// ---------- risiko. SUMBER: Risk Engine (FR-RISK-01 s.d. 20) ----------
const manualRisk = () => ((H.S.account || {}).positions || []).reduce((s, p) => s + (p.sl > 0 ? Math.max(0, (p.side === 'LONG' ? p.mark - p.sl : p.sl - p.mark) * p.qty) : p.margin), 0) / equity();
const riskOpen = () => manualRisk() + BOTS.filter((B) => ST.res[B.id] && ST.res[B.id].open).length * RULES.trade;
const dayLoss = () => Math.max(0, (ST.dayEq - equity()) / ST.dayEq);
async function atrOf(sym) { const c = await H.S.be.candles({ symbol: sym, tf: '1h', limit: 60, atr: 14 }); return c.atr[c.atr.length - 1].v; }
async function sizeRisk(pct) {
  const S = H.S, q = S.quotes[S.symbol] || {}, tick = I(S.symbol).tick, d = H.decimals(tick), ref = S.kind === 'MARKET' ? (S.side === 'LONG' ? q.ask : q.bid) : +$(S.kind === 'STOP' ? 'tkStop' : 'tkLimit').value, k = S.side === 'LONG' ? 1 : -1;
  let sl = +$('tkSl').value; if (!(sl > 0) || (ref - sl) * k <= 0) { const a = await atrOf(S.symbol); sl = H.snap(ref - k * a * 1.5, tick); $('tkSl').value = sl.toFixed(d); $('tkTp').value = H.snap(ref + k * a * 3, tick).toFixed(d); }
  $('tkQty').value = round(equity() * pct / 100 / Math.abs(ref - sl)); H.renderTicket();
}
// Batas yang dilewati order manual. Pengguna diperingatkan, tidak dihalangi (K-21, FR-BOT-29).
function limits(qty, ref) {
  const S = H.S, a = S.account ? S.account.account : { marginUsed: 0 }, eq = equity(), sl = +$('tkSl').value, k = S.side === 'LONG' ? 1 : -1, loss = sl > 0 ? (ref - sl) * k * qty : 0, not = qty * ref, pos = ((S.account || {}).positions || []).reduce((s, p) => s + p.qty * p.mark, 0), g = gate(S.symbol), o = [], pc = (v) => (v * 100).toFixed(1) + '%';
  if (!(qty > 0) || !(ref > 0)) return o;
  if (loss / eq > RULES.trade * 1.05) o.push(`Rugi bila kena stop loss ${H.fm(loss)} (${pc(loss / eq)}). Batas per posisi 1%.`);
  if (riskOpen() + loss / eq > RULES.combined) o.push(`Risiko gabungan menjadi ${pc(riskOpen() + loss / eq)}. Batas 6%.`);
  if ((a.marginUsed + not / 100) / eq > RULES.margin) o.push(`Margin terpakai menjadi ${pc((a.marginUsed + not / 100) / eq)}. Batas 30%.`);
  if ((pos + not) / eq > RULES.lev) o.push(`Leverage efektif menjadi ${((pos + not) / eq).toFixed(1)}×. Batas 10×.`);
  if (dayLoss() >= RULES.soft) o.push(`Rugi hari ini sudah ${pc(dayLoss())}. Batasnya ${dayLoss() >= RULES.hard ? '5%' : '3%'}.`);
  if (g.v === 'LOCKOUT') o.push(`${g.e.n}, ${until(g.e.t)}. Harga bisa melompat.`);
  return o;
}
let last = [0, 0];
function confirmOrder(send) {
  if (ST.kill) return; const l = limits(...last); if (!(+$('tkSl').value > 0)) l.unshift('Belum ada stop loss, jadi ruginya tidak dibatasi.');
  if (!l.length) return send(); dialog('Order ini melewati batas', l, [['Cancel', '', null], [$('tkSubmit').textContent, 'red', send]]);
}
function ticket(qty, ref) {
  const el = $('tkLoss'), wn = $('tkWarn'); if (!H) return; last = [qty, ref]; const l = ST.kill ? ['Kill switch aktif. Lepas di menu Risk untuk membuka posisi baru.'] : limits(qty, ref);
  wn.hidden = !l.length; wn.innerHTML = l.map((x) => `<p>${x}</p>`).join(''); if (ST.kill) $('tkSubmit').disabled = true; const sl = +$('tkSl').value, k = H.S.side === 'LONG' ? 1 : -1;
  if (!(sl > 0)) { el.textContent = 'No stop loss'; el.className = 'ai-warn'; return; }
  const v = (ref - sl) * k * qty, p = v / equity() * 100; el.textContent = v > 0 ? `${H.fm(v)} (${p.toFixed(2)}%)` : 'Wrong side'; el.className = v <= 0 || p > 1.05 ? 'ai-warn' : '';
}

// ---------- gambar kecil ----------
function fit(c) { const r = c.getBoundingClientRect(), d = window.devicePixelRatio || 1; if (!r.width) return null; if (c.width !== Math.round(r.width * d) || c.height !== Math.round(r.height * d)) { c.width = Math.round(r.width * d); c.height = Math.round(r.height * d); } const x = c.getContext('2d'); x.setTransform(d, 0, 0, d, 0, 0); x.clearRect(0, 0, r.width, r.height); return { x, w: r.width, h: r.height }; }
function spark(c, v, col) { const f = fit(c); if (!f) return; const hi = Math.max(...v), lo = Math.min(...v); f.x.beginPath(); v.forEach((p, i) => f.x[i ? 'lineTo' : 'moveTo'](1 + i / (v.length - 1) * (f.w - 2), 2 + (hi - p) / ((hi - lo) || 1) * (f.h - 4))); f.x.strokeStyle = col; f.x.lineWidth = 1.4; f.x.stroke(); }
function mark(x, px, py, d, s) { x.fillStyle = d > 0 ? '#93b4f5' : '#fbbf4a'; x.beginPath(); x.moveTo(px, py); x.lineTo(px - s, py + d * s * 1.6); x.lineTo(px + s, py + d * s * 1.6); x.fill(); }
function exitDot(x, px, py, R) { x.beginPath(); x.arc(px, py, 3.6, 0, 7); x.fillStyle = R > 0 ? '#16c784' : '#ea3943'; x.fill(); x.lineWidth = 1.5; x.strokeStyle = '#0c0e13'; x.stroke(); }
function mini(cv, B, r, n) {
  const f = fit(cv); if (!f) return; const { x, w, h } = f, b = r.bars.slice(-n), o = r.bars.length - b.length; x.font = '11px ui-monospace,Menlo,Consolas,monospace';
  const ax = Math.ceil(x.measureText(pr(B.sym, r.px)).width) + 12, W = w - ax, cw = W / (b.length + 1), X = (i) => (i - o + 0.7) * cw;
  let hi = Math.max(...b.map((k) => k.h)), lo = Math.min(...b.map((k) => k.l)); if (r.open) { hi = Math.max(hi, r.open.px, r.open.sl); lo = Math.min(lo, r.open.px, r.open.sl); } const pad = (hi - lo) * 0.1; hi += pad; lo -= pad; const Y = (p) => (hi - p) / (hi - lo) * h;
  x.textBaseline = 'middle'; const g = h > 200 ? 6 : 4; for (let i = 1; i < g; i++) { const y = Math.round(h * i / g) + 0.5; x.fillStyle = '#161a22'; x.fillRect(0, y, W, 1); if (Math.abs(y - Y(r.px)) > 15) { x.fillStyle = '#7d8698'; x.fillText(pr(B.sym, hi - (hi - lo) * i / g), W + 6, y); } }
  r.lines.forEach((l, q) => { x.beginPath(); let s = 0; for (let i = o; i < r.bars.length; i++) { if (!isFinite(l[i])) continue; x[s ? 'lineTo' : 'moveTo'](X(i), Y(l[i])); s = 1; } x.strokeStyle = q ? '#3b82f6' : '#f0b90b'; x.lineWidth = 1.2; x.stroke(); });
  b.forEach((k, j) => { const q = X(j + o); x.fillStyle = k.c >= k.o ? '#16c784' : '#ea3943'; x.fillRect(q - 0.5, Y(k.h), 1, Math.max(1, Y(k.l) - Y(k.h))); x.fillRect(q - cw * 0.35, Y(Math.max(k.o, k.c)), Math.max(1, cw * 0.7), Math.max(1, Math.abs(Y(k.o) - Y(k.c)))); });
  const at = (t) => OT.findBarIndex(r.bars, t);
  for (const t of r.T.concat(r.open || [])) { const i = at(t.t0); if (i >= o) mark(x, X(i), t.d > 0 ? Y(r.bars[i].l) + 4 : Y(r.bars[i].h) - 4, t.d, 4); if (t.t1) { const j = at(t.t1); if (j >= o) exitDot(x, X(j), Y(t.out), t.R); } }
  if (r.open) { x.setLineDash([5, 4]); x.lineWidth = 1; for (const [p, c, s] of [[r.open.px, '#d7dce5', 'Entry'], [r.open.sl, '#f87171', 'SL']]) { x.strokeStyle = c; x.beginPath(); x.moveTo(0, Y(p)); x.lineTo(W, Y(p)); x.stroke(); const ty = Math.max(9, Math.min(h - 9, Y(p))), tw = x.measureText(s).width + 8; x.fillStyle = '#0c0e13'; x.fillRect(4, ty - 8, tw, 16); x.fillStyle = c; x.fillText(s, 8, ty); } x.setLineDash([]); }
  const u = r.bars[r.bars.length - 1], y = Y(r.px); x.fillStyle = u.c >= u.o ? '#16c784' : '#ea3943'; x.fillRect(W + 1, y - 9, ax - 1, 18); x.fillStyle = u.c >= u.o ? '#04140d' : '#fff'; x.fillText(pr(B.sym, r.px), W + 6, y);
}

// ---------- potongan tampilan ----------
const sw = (B) => `<button type="button" class="sw" role="switch" data-sw="${B.id}" aria-checked="${active(B)}" aria-label="Run ${B.name}"></button>`;
const w = (k, on, l) => `<button type="button" class="sw" role="switch" data-w="${k}" aria-checked="${!!on}" aria-label="${l}"></button>`;
function doing(B) {
  const r = ST.res[B.id]; if (!r) return 'Menyiapkan data'; if (!live(B)) return '<span class="muted">Berhenti</span>';
  if (r.open) return `<b class="${cls(openPct(r))}">${sg(openPct(r), 2)}</b> Pegang ${r.open.d > 0 ? 'beli' : 'jual'} dari ${pr(B.sym, r.open.px)}${ST.stop[B.id] ? ', lalu berhenti' : ''}`;
  const g = gate(B.sym), b = blocked(); if (b) return b; if (g.v === 'LOCKOUT') return `Ditahan Event Gate: ${g.e.n}`;
  return `${B.wait}<span class="prog"><i style="width:${Math.round(r.near * 100)}%"></i></span>`;
}
const list = () => { const q = ST.q.toLowerCase(), l = BOTS.filter((B) => (ST.type === 'All' || B.type === ST.type) && (!q || `${B.id} ${B.name} ${B.how} ${B.type} ${I(B.sym).symbol}`.toLowerCase().includes(q))), R = (B) => ST.res[B.id] || { ret: 0, win: 0, dd: 0 }; if (ST.sort === 'ret') l.sort((a, b) => R(b).ret - R(a).ret); if (ST.sort === 'win') l.sort((a, b) => R(b).win - R(a).win); if (ST.sort === 'dd') l.sort((a, b) => R(b).dd - R(a).dd); return l; };
const met = (k, v, c = '', d = '') => `<div><small>${k}</small><b class="${c}" ${d}>${v}</b></div>`;
const metrics = (r, id, all) => met('Return', sg(r.ret), cls(r.ret), `data-x="${id}.ret"`) + met('Win rate', r.win.toFixed(0) + '%', '', `data-x="${id}.win"`) + met('Max DD', r.dd.toFixed(1) + '%') + (all ? met('Trades', r.T.length) + met('P/L ratio', r.pl.toFixed(2)) + met('Expectancy', sg(r.exp, 2, 'R'), cls(r.exp)) : '');
const badge = (B) => `<span class="bg" style="color:var(${TYPE[B.type]})">${B.id}</span>`;
const head = (t, sub, extra = '') => `<div class="ov-h"><h1 id="ovT">${t}</h1><span class="muted sub" id="ovS">${sub}</span>${extra}<button class="xx" data-close aria-label="Tutup ${t}">✕</button></div>`;
const V = {
  menu: () => head('Menu', '') + `<div class="lnav">${[['signals', 'Signals', 'Hasil riset per instrumen'], ['saksi', 'SAKSI', 'Bukti dan rapor strategi'], ['events', 'Events', 'Kalender dan Event Gate'], ['risk', 'Risk', 'Batas rugi dan kill switch'], ['system', 'System', 'Engine, data, koneksi']].map(([k, a, b]) => `<button data-v="${k}"><b>${a}</b><span>${b}</span></button>`).join('')}</div>`,
  // SUMBER: Bot Engine Manager (FR-BOT-02, 04, 11)
  bots: () => { const L = list();
    return head('Bots', '', `<label>Full auto <button type="button" class="sw" role="switch" id="full" aria-checked="${auto()}" aria-label="Full auto"></button></label><button class="act red" id="stopAll" ${BOTS.some(live) ? '' : 'disabled'}>Stop all</button>`) + `<div class="ov-b">
    <section class="box flow" id="flow" aria-label="Worker">${flow()}</section>
    <div class="ctl"><div class="q"><input id="bq" type="search" placeholder="Search bots, rules or symbol" aria-label="Search bots" value="${H.esc(ST.q)}"><kbd>/</kbd></div><div class="seg" id="bt">${['All', 'Trend', 'Reversion', 'Breakout'].map((t) => `<button data-t="${t}" class="${ST.type === t ? 'on' : ''}" aria-pressed="${ST.type === t}">${t} <span class="n">${t === 'All' ? BOTS.length : BOTS.filter((b) => b.type === t).length}</span></button>`).join('')}</div><select id="bs" aria-label="Sort bots">${[['default', 'Default order'], ['ret', 'Return'], ['win', 'Win rate'], ['dd', 'Smallest drawdown']].map(([k, t]) => `<option value="${k}" ${ST.sort === k ? 'selected' : ''}>${t}</option>`).join('')}</select><button class="act" id="codeAll" style="padding:7px 11px">Rule code</button></div>
    <section class="box tw"><table class="tbl"><thead><tr><th>Bot</th><th class="hm">Type</th><th class="hm">Market</th><th class="hm">Equity 30d</th><th class="hm">Now</th><th class="num">Return</th><th class="num hm">Win rate</th><th class="num hm">Max DD</th><th class="num hm">P/L</th><th class="num">Run</th></tr></thead><tbody>${L.map((B) => { const r = ST.res[B.id]; return `<tr><td><div class="bot">${badge(B)}<div><button class="lnk" data-det="${B.id}">${B.name}</button><small>${B.how}</small><div class="sm now" data-do="${B.id}">${doing(B)}</div></div></div></td><td class="hm"><span class="dot" style="background:var(${TYPE[B.type]})"></span>${B.type}</td><td class="hm">${I(B.sym).symbol} · ${B.tf}</td><td class="hm"><canvas class="sp" data-eq="${B.id}"></canvas></td><td class="hm now" data-do="${B.id}">${doing(B)}</td><td class="num ${cls(r.ret)}" data-x="${B.id}.ret">${sg(r.ret)}</td><td class="num hm" data-x="${B.id}.win">${r.win.toFixed(0)}%</td><td class="num hm">${r.dd.toFixed(1)}%</td><td class="num hm">${r.pl.toFixed(2)}</td><td class="num">${sw(B)}</td></tr>`; }).join('')}</tbody></table>${L.length ? '' : '<div class="empty">Tidak ada bot yang cocok. Hapus pencarian atau filter.</div>'}</section>
    <section class="cards">${L.map((B) => { const r = ST.res[B.id]; return `<article class="card"><header>${badge(B)}<b>${B.name}</b><span class="bg">${I(B.sym).symbol} ${B.tf}</span></header><canvas data-lv="${B.id}" role="img" aria-label="Candle ${I(B.sym).symbol} dengan titik masuk dan keluar ${B.name}"></canvas><div class="now" data-do="${B.id}">${doing(B)}</div><div class="met">${metrics(r, B.id)}</div><div class="ft"><button class="act" data-bchart="${B.id}">Open on chart</button><button class="act" data-det="${B.id}">Detail</button><label>Run ${sw(B)}</label></div></article>`; }).join('')}</section>
    <p class="ai-note">Return dihitung dari aturan bot pada 30 hari harga simulasi, risiko 1% per posisi, biaya sudah dipotong. Bukan hasil live.</p></div>`; },
  signals: () => { const l = ranked(); return head('Signals', 'Diurutkan Discovery dari bukti paling kuat') + `<div class="ov-b"><div class="cols"><section class="box tw"><table class="tbl"><thead><tr><th>#</th><th>Symbol</th><th>Decision</th><th class="hm">Evidence</th><th>Event</th><th>Risk</th><th class="num hm">Net RR</th></tr></thead><tbody>${l.map((s, n) => `<tr data-pick="${s.sym}" class="${s.sym === ST.sel ? 'on' : ''}"><td>${n + 1}</td><td><button class="lnk">${I(s.sym).symbol}</button></td><td class="${s.dir > 0 ? 'up' : s.dir < 0 ? 'down' : 'muted'}"><b>${dec(s)}</b></td><td class="hm txt">${s.say.filter((x) => x[0]).map((x) => x[1]).join(', ') || 'Bukti seimbang'}</td><td>${tag(s.g.v)}</td><td>${s.risk ? tag(s.risk) : '<span class="muted">none</span>'}</td><td class="num hm">${s.dir ? s.rr.toFixed(2) : ''}</td></tr>`).join('')}</tbody></table></section><section class="box" id="sigCard">${card(ST.sig[ST.sel])}</section></div></div>`; },
  // SUMBER: Evidence Ledger + laporan SAKSI (FR-SAKSI-03, 06, 23)
  saksi: () => { const B = bot(ST.ev), r = ST.res[B.id], cell = Array.from({ length: 5 }, () => Array.from({ length: 6 }, () => [0, 0]));
    for (const t of r.T) { const q = new Date(t.t0 * 1000), d = q.getDay(); if (d > 0 && d < 6) { const k = cell[d - 1][Math.floor(q.getHours() / 4)]; k[0] += t.R; k[1]++; } } const hot = Math.max(0.5, ...cell.flat().map((k) => Math.abs(k[0] / (k[1] || 1))));
    return head('SAKSI', 'Menilai setiap sinyal tanpa uang asli') + `<div class="ov-b"><section class="box tw"><h2>Strategy evidence</h2><table class="tbl"><thead><tr><th>Strategy</th><th>Status</th><th class="num">Samples</th><th class="num">Expectancy</th><th class="num hm">Win rate</th><th class="num hm">P/L</th><th class="num hm">Max DD</th></tr></thead><tbody>${BOTS.map((b) => { const x = ST.res[b.id]; return `<tr data-ev="${b.id}" data-pick class="${b.id === B.id ? 'on' : ''}"><td><button class="lnk">${b.name.replace(' Bot', '')}</button></td><td><span class="bg b">RESEARCH</span></td><td class="num">${x.T.length}</td><td class="num ${cls(x.exp)}">${sg(x.exp, 2, 'R')}</td><td class="num hm">${x.win.toFixed(0)}%</td><td class="num hm">${x.pl.toFixed(2)}</td><td class="num hm">${x.dd.toFixed(1)}%</td></tr>`; }).join('')}</tbody></table></section>
    <div class="half"><section class="box"><h2>${B.name.replace(' Bot', '')}: average R by hour</h2><div class="heat"><span></span>${['00', '04', '08', '12', '16', '20'].map((h) => `<small>${h}:00</small>`).join('')}${cell.map((row, i) => `<small>${['Sen', 'Sel', 'Rab', 'Kam', 'Jum'][i]}</small>` + row.map(([v, n]) => { const m = n ? v / n : 0; return `<i title="${n ? `${n} sampel, rata-rata ${sg(m, 2, 'R')}` : 'Belum ada sampel'}" style="${n ? `background:rgba(${m >= 0 ? '22,199,132' : '234,57,67'},${(0.14 + 0.5 * Math.abs(m) / hot).toFixed(2)})` : ''}">${n ? sg(m, 1, '') : ''}</i>`; }).join('')).join('')}</div><p class="ai-note" style="padding:0 12px 12px">Sampel per kotak masih sedikit. Pakai untuk mencari pola, bukan sebagai bukti.</p></section>
    <section class="box tw"><h2>Evidence ledger</h2><table class="tbl"><thead><tr><th>Closed</th><th>Side</th><th class="num">Entry</th><th class="num">Exit</th><th class="num">R</th><th class="hm">Reason</th></tr></thead><tbody>${r.T.slice(-9).reverse().map((t) => `<tr><td>${hm(t.t1)}</td><td class="${t.d > 0 ? 'up' : 'down'}">${t.d > 0 ? 'LONG' : 'SHORT'}</td><td class="num">${pr(B.sym, t.px)}</td><td class="num">${pr(B.sym, t.out)}</td><td class="num ${cls(t.R)}">${sg(t.R, 2, '')}</td><td class="hm">${t.why}</td></tr>`).join('')}</tbody></table></section></div></div>`; },
  events: () => head('Events', 'Jadwal contoh, belum dari sumber kalender') + `<div class="ov-b"><div class="cols"><section class="box tw"><h2>Calendar</h2><table class="tbl"><thead><tr><th>Time</th><th>Event</th><th>Impact</th><th class="hm">Affects</th><th class="num">When</th></tr></thead><tbody>${EV.map((e) => `<tr><td>${hm(e.t)}</td><td class="txt">${e.n}</td><td><span class="bg ${['', '', 'o', 'r'][e.imp]}">${['', 'LOW', 'MEDIUM', 'HIGH'][e.imp]}</span></td><td class="hm">${e.s.map((s) => I(s).symbol).join(', ')}</td><td class="num ${e.t < now() ? 'muted' : ''}">${until(e.t)}</td></tr>`).join('')}</tbody></table></section>
    <section class="box"><h2>Event Gate</h2><table class="tbl"><tbody>${H.S.instruments.map((i) => { const g = gate(i.id); return `<tr><td><b>${i.symbol}</b></td><td class="num">${tag(g.v)}</td></tr>`; }).join('')}</tbody></table><p class="ai-note pad" style="padding:12px">Bot tidak membuka posisi 15 menit sebelum dan sesudah event HIGH. Order manual hanya diperingatkan.</p></section></div></div>`,
  risk: () => { const a = H.S.account ? H.S.account.account : { marginUsed: 0, equity: 10000 }, lev = ((H.S.account || {}).positions || []).reduce((s, p) => s + p.qty * p.mark, 0) / a.equity, row = (n, u, m, f, note) => { const k = Math.min(1, u / m); return `<tr><td class="txt"><b>${n}</b><div class="muted">${note}</div></td><td class="num">${f(u)}</td><td class="num">${f(m)}</td><td class="hm"><span class="use"><i class="${k > 0.99 ? 'r' : k > 0.66 ? 'o' : ''}" style="width:${k * 100}%"></i></span></td></tr>`; }, pc = (v) => (v * 100).toFixed(1) + '%';
    return head('Risk', 'Bot tidak bisa mengubah batas ini', ST.kill ? '<button class="act" id="unkill">Release kill switch</button>' : '<button class="act red" id="kill">Kill switch</button>') + `<div class="ov-b">${ST.kill ? '<div class="msg err">Kill switch aktif. Tidak ada posisi baru sampai kamu melepasnya. Posisi yang terbuka masih bisa ditutup.</div>' : ''}<div class="cols"><section class="box tw"><h2>Master rules</h2><table class="tbl"><thead><tr><th>Rule</th><th class="num">Used</th><th class="num">Limit</th><th class="hm">Usage</th></tr></thead><tbody>${row('Risiko gabungan', riskOpen(), RULES.combined, pc, 'Semua posisi terbuka bila kena stop loss')}${row('Rugi hari ini, tahan', dayLoss(), RULES.soft, pc, 'Bot berhenti membuka posisi baru')}${row('Rugi hari ini, berhenti', dayLoss(), RULES.hard, pc, 'Semua bot dihentikan, posisinya tetap dijaga stop loss')}${row('Margin terpakai', a.marginUsed / a.equity, RULES.margin, pc, 'Dari equity')}${row('Leverage efektif', lev, RULES.lev, (v) => v.toFixed(1) + '×', 'Nilai posisi dibagi equity')}<tr><td class="txt"><b>Risiko per posisi</b><div class="muted">Ukuran posisi bot dihitung dari sini</div></td><td></td><td class="num">1.0%</td><td class="hm"></td></tr><tr><td class="txt"><b>Net RR minimum</b><div class="muted">Untung dibanding rugi sesudah biaya</div></td><td></td><td class="num">1.50</td><td class="hm"></td></tr></tbody></table></section>
    <section class="box"><h2>Automation level</h2><div class="pad"><div class="lvls" role="radiogroup" aria-label="Automation level">${[[0, 'L0 Research only', 'Bot menganalisis dan mencatat saja.'], [1, 'L1 Notify', 'Bot memberi sinyal, kamu yang membuka posisi.'], [2, 'L2 Approve', 'Menyusul. Bot menyiapkan order, kamu menyetujui.'], [3, 'L3 Auto-trade', 'Bot membuka posisi sendiri di dalam batas ini.']].map(([k, t, d]) => `<button role="radio" data-lvl="${k}" aria-checked="${ST.level === k}" ${k === 2 ? 'disabled' : ''}><b>${t}</b><span>${d}</span></button>`).join('')}</div><p class="ai-note" style="margin-top:10px">Akun demo. Di akun live, L3 hanya terbuka untuk strategi yang sudah lolos bukti SAKSI.</p></div></section></div></div>`; },
  // SUMBER: health check Engine API + profil koneksi (FR-PLAT-02, 06)
  system: () => head('System', 'Prototipe berjalan di browser') + `<div class="ov-b"><div class="cols"><section class="box tw"><h2>Services</h2><table class="tbl"><tbody>${[['Engine', 'Simulasi di browser', 'DEMO', 'b'], ['Market data', 'Harga acak, 5 instrumen', 'SIMULATED', 'b'], ['Recorder', 'Belum tersambung ke engine', 'OFF', ''], ['SAKSI', 'Menilai 6 strategi contoh', 'RUNNING', 'g'], ['Broker', 'Belum ada akun', 'OFF', '']].map(([a, b, c, k]) => `<tr><td><b>${a}</b></td><td class="txt">${b}</td><td class="num"><span class="bg ${k}">${c}</span></td></tr>`).join('')}</tbody></table></section>
    <section class="box"><h2>Connect an engine</h2><form class="pad ticket" id="conn"><div><label class="lbl" for="cN">Name</label><input class="inp" id="cN" placeholder="VPS Singapore" required></div><div><label class="lbl" for="cA">Address</label><input class="inp" id="cA" placeholder="https://engine.example.com" required></div><div><label class="lbl" for="cC">Pairing code</label><input class="inp" id="cC" placeholder="Tampil di layar engine" autocomplete="off" required></div><button class="submit buy">Pair this device</button><div class="msg" id="cM"></div></form></section></div></div>`,
};
function flow() {
  const run = BOTS.filter(active), hold = BOTS.filter((B) => live(B) && ST.res[B.id].open), top = ranked()[0], g = H.S.instruments.map((i) => gate(i.id).v), bad = g.filter((v) => v !== 'CLEAR').length, on = '<span class="bg">ALWAYS ON</span>';
  return `<div><b>Discovery</b>${w('disc', ST.w.disc, 'Discovery')}<span>${ST.w.disc ? `Teratas: ${top ? I(top.sym).symbol : 'memindai'}` : 'Dimatikan'}</span></div><div><b>Research</b>${w('res', ST.w.res, 'Research')}<span>${ST.w.res ? `${run.length} strategi jalan` : 'Dimatikan'}</span></div><div><b>Event Gate</b>${on}<span>${bad ? `${bad} instrumen dekat event` : 'Semua CLEAR'}</span></div><div><b>Risk</b>${on}<span>${(riskOpen() * 100).toFixed(1)}% dari 6% terpakai</span></div><div><b>Executor</b>${w('exe', ST.w.exe, 'Executor')}<span>${blocked() || `${hold.length} posisi bot terbuka`}</span></div><div><b>SAKSI</b>${on}<span>${BOTS.reduce((s, B) => s + ST.res[B.id].T.length, 0)} hasil dinilai</span></div>`;
}
const side = {
  sig: () => { $('sigPane').innerHTML = card(ST.sig[H.S.symbol]); },
  bots: () => { $('botPane').innerHTML = `<div class="mini"><b>Full auto</b><button type="button" class="sw" role="switch" data-full aria-checked="${auto()}" aria-label="Full auto"></button></div>` + BOTS.map((B) => `<div class="mini ${ST.show === B.id ? 'on' : ''}"><button class="lnk" data-bchart="${B.id}">${B.name}</button>${sw(B)}<span class="m">${I(B.sym).symbol} · ${B.tf}</span><span class="mono ${cls(ST.res[B.id].ret)}" data-x="${B.id}.ret">${sg(ST.res[B.id].ret)}</span><div class="now" data-do="${B.id}">${doing(B)}</div></div>`).join(''); },
};
function activity() {
  if (!H) return; const past = ST.log.map((l) => [l.t, bot(l.b), l.what, l.px, l.R]).concat(BOTS.flatMap((B) => (ST.res[B.id] ? ST.res[B.id].T.slice(-6) : []).filter((t) => t.t1 < T0).map((t) => [t.t1, B, t.why, t.out, t.R]))).sort((a, b) => b[0] - a[0]).slice(0, 40);
  $('bBots').innerHTML = `<table class="tbl"><tr><th>Time</th><th>Bot</th><th>Symbol</th><th>Activity</th><th>Price</th><th>Result</th></tr>${past.map(([t, B, a, p, R]) => `<tr><td>${hm(t)}</td><td>${B.name}</td><td>${I(B.sym).symbol}</td><td>${a}</td><td>${p ? pr(B.sym, p) : ''}</td><td class="${cls(R || 0)}">${R == null ? '' : sg(R, 2, 'R')}</td></tr>`).join('')}</table>`;
}
function live_() { // hanya bagian yang bergerak
  const run = BOTS.filter(active), hold = BOTS.filter((B) => live(B) && ST.res[B.id] && ST.res[B.id].open); $('nBots').textContent = run.length || '';
  if (ST.view === 'bots') { const usd = hold.reduce((s, B) => s + openR(ST.res[B.id]), 0) * 100; $('ovS').innerHTML = `${run.length} dari 6 jalan, ${hold.length} pegang posisi${hold.length ? `, <span class="mono ${cls(usd)}">${usd >= 0 ? '+' : '-'}$${Math.abs(usd).toFixed(2)}</span>` : ''}`; const f = flow(), el = $('flow'); if (el.dataset.h !== f && !el.contains(document.activeElement)) { el.innerHTML = f; el.dataset.h = f; } }
  for (const B of BOTS) { const r = ST.res[B.id]; if (!r) continue; const q = (a) => document.querySelectorAll(`[data-${a}="${B.id}"]`);
    for (const c of q('eq')) spark(c, r.eq.filter((_, i) => i % 24 === 0 || i === r.eq.length - 1), r.ret >= 0 ? '#16c784' : '#ea3943');
    for (const c of q('lv')) mini(c, B, r, 52);
    for (const e of q('do')) { const h = doing(B); if (e.dataset.h !== h) { e.innerHTML = h; e.dataset.h = h; } }
    for (const e of document.querySelectorAll(`[data-x="${B.id}.ret"]`)) { e.textContent = sg(r.ret); e.classList.toggle('up', r.ret > 0); e.classList.toggle('down', r.ret < 0); }
    for (const e of document.querySelectorAll(`[data-x="${B.id}.win"]`)) e.textContent = r.win.toFixed(0) + '%'; }
}
function paint() { if (!H) return; if (ST.view) { const o = $('ov'), y = o.scrollTop; o.innerHTML = V[ST.view](); o.scrollTop = y; } if (ST.side === 'botPane') side.bots(); if (ST.side === 'sigPane') side.sig(); live_(); H.draw(); }
function nav() { for (const b of document.querySelectorAll('#nav [data-v],#mnav button')) b.classList.toggle('on', b.dataset.v ? b.dataset.v === ST.view || (b.dataset.v === 'menu' && ['signals', 'saksi', 'events', 'risk', 'system'].includes(ST.view)) : !ST.view && b.dataset.m === document.body.dataset.m); }
function openView(v) { if (ST.view === v) return closeView(); ST.view = v; $('ov').hidden = false; $('ov').scrollTop = 0; if (v === 'signals') ST.sel = H.S.symbol; paint(); nav(); }
function closeView() { ST.view = null; $('ov').hidden = true; $('ov').innerHTML = ''; nav(); }
function mobile(m) { document.body.dataset.m = m; nav(); }

// ---------- detail bot ----------
function detail(id) {
  const B = bot(id), r = ST.res[id], d = $('det');
  d.innerHTML = `<div class="hd">${badge(B)}<div><h2 id="detT">${B.name}</h2><span class="muted">${B.type}, ${I(B.sym).symbol} ${B.tf}, order ${B.order}</span></div>${sw(B)}<button class="xx" data-dx aria-label="Tutup detail">✕</button></div><canvas id="detC" role="img" aria-label="Chart ${B.name}"></canvas><div class="now" style="padding:10px 16px" data-do="${id}">${doing(B)}</div><div class="met">${metrics(r, id, 1)}</div>
  <div class="spec"><div><b>Entry order</b>${B.entry}</div><div><b>Exit order</b>${B.exit}</div><div><b>Max position size</b>Risiko 1% dari equity, satu posisi dalam satu waktu.</div><div><b>Kill switch</b>Bot berhenti membuka posisi saat kill switch aktif. Menyala lagi hanya oleh kamu.</div></div><pre class="code">${H.esc(B.code)}</pre>
  <div class="tw"><table class="tbl"><thead><tr><th>Closed</th><th>Side</th><th class="num">Entry</th><th class="num">Exit</th><th class="num">R</th><th class="hm">Reason</th></tr></thead><tbody>${r.T.slice(-6).reverse().map((t) => `<tr><td>${hm(t.t1)}</td><td class="${t.d > 0 ? 'up' : 'down'}">${t.d > 0 ? 'LONG' : 'SHORT'}</td><td class="num">${pr(B.sym, t.px)}</td><td class="num">${pr(B.sym, t.out)}</td><td class="num ${cls(t.R)}">${sg(t.R, 2, '')}</td><td class="hm">${t.why}</td></tr>`).join('')}</tbody></table></div><div class="row" style="padding:0 16px 16px"><button class="act pri" data-bchart="${id}">Open on chart</button></div>`;
  ST.det = id; if (!d.open) d.showModal(); d.scrollTop = 0; mini($('detC'), B, r, innerWidth < 700 ? 50 : 110);
}
function dialog(t, p, btns, input) {
  const d = $('dlg'); d.innerHTML = `<form method="dialog"><h2>${H.esc(t)}</h2>${Array.isArray(p) ? `<ul class="why" style="margin:10px 0 14px">${p.map((x) => `<li class="no">${H.esc(x)}</li>`).join('')}</ul>` : p ? `<p>${H.esc(p)}</p>` : ''}${input != null ? `<input class="inp" id="dlgIn" maxlength="120" aria-label="${H.esc(t)}" value="${H.esc(input)}" style="margin-top:12px">` : ''}<div class="row">${btns.map(([l, c], i) => `<button type="${i ? 'submit' : 'button'}" class="act ${c}" data-i="${i}">${l}</button>`).join('')}</div></form>`;
  d.querySelector('form').onsubmit = (e) => { e.preventDefault(); const i = e.submitter ? +e.submitter.dataset.i : btns.length - 1, v = input != null ? $('dlgIn').value.trim() : 0; d.close(); if (btns[i][2] && (input == null || v)) btns[i][2](v); }; d.querySelector('[data-i="0"]').onclick = () => d.close(); d.showModal(); if (input != null) $('dlgIn').focus();
}
const ask = (t, v, cb) => dialog(t, '', [['Cancel', '', null], ['Save', 'pri', cb]], v);
const sure = (t, p, ok, cb) => dialog(t, p, [['Cancel', '', null], [ok, 'red', cb]]);
function codeAll() { const d = $('det'); d.innerHTML = `<div class="hd"><div><h2 id="detT">Rule code</h2><span class="muted">Aturan yang dijalankan keenam bot</span></div><button class="xx" data-dx aria-label="Tutup kode">✕</button></div>${BOTS.map((B) => `<div class="bot" style="padding:12px 16px 8px">${badge(B)}<b>${B.name}</b></div><pre class="code">${H.esc(B.code)}</pre>`).join('')}`; ST.det = null; d.showModal(); d.scrollTop = 0; }
function full() {
  if (ST.kill) return H.toast('Kill switch masih aktif', 'Lepas dulu di menu Risk.', 'warn');
  if (auto()) return sure('Matikan full auto?', 'Semua bot berhenti dan posisi bot ditutup di harga sekarang. Posisi manual kamu tidak ikut ditutup.', 'Stop all', () => stopAll('Full auto dimatikan'));
  ST.level = 3; ST.w = { disc: 1, res: 1, exe: 1 }; Promise.all(BOTS.filter((B) => !live(B) || ST.stop[B.id]).map(start)).then(paint); H.toast('Full auto menyala', 'Semua worker jalan di akun demo.');
}

// ---------- kejadian ----------
document.addEventListener('click', (e) => {
  if (!H) return; const b = e.target.closest('button,tr[data-pick]'); if (!b) return; const D = b.dataset, tr = e.target.closest('tr[data-pick]');
  if (D.sw) { toggle(bot(D.sw)); if ($('det').open && ST.det) setTimeout(() => ST.det && $('det').open && detail(ST.det), 150); }
  else if (D.w) { ST.w[D.w] = ST.w[D.w] ? 0 : 1; setBlock(); }
  else if (b.id === 'full' || 'full' in D) full();
  else if (b.id === 'stopAll') sure('Hentikan semua bot?', 'Posisi bot ditutup di harga sekarang. Posisi manual kamu tidak ikut ditutup.', 'Stop all', () => stopAll('Stop all'));
  else if (b.id === 'kill') sure('Aktifkan kill switch?', 'Tidak ada posisi baru, baik dari bot maupun dari kamu. Order yang belum terisi dibatalkan. Posisi yang sudah terbuka tetap dijaga stop loss dan bisa kamu tutup sendiri.', 'Kill switch', async () => { ST.kill = true; holdAll('Kill switch'); setBlock(); for (const o of ((H.S.account || {}).orders || [])) await H.S.be.cancelOrder(o.id).catch(() => {}); H.loadAccount(); H.renderTicket(); });
  else if (b.id === 'unkill') sure('Lepas kill switch?', 'Bot tidak menyala sendiri. Kamu tetap harus menjalankannya satu per satu.', 'Release', () => { ST.kill = false; setBlock(); H.renderTicket(); });
  else if (b.id === 'codeAll') codeAll();
  else if (D.lvl) { ST.level = +D.lvl; setBlock(); }
  else if (D.det) detail(D.det);
  else if ('dx' in D) $('det').close();
  else if (D.bchart) { const B = bot(D.bchart); ST.show = B.id; $('det').close(); toChart(B.sym, B.tf); if (innerWidth > 900) H.showSide('botPane'); else H.toast(B.name, 'Segitiga = masuk, titik = keluar.'); }
  else if (D.draw) drawPlan(ST.sig[D.draw]); else if (D.fill) fill(ST.sig[D.fill]); else if (D.chart) toChart(+D.chart);
  else if (tr && tr.dataset.ev) { ST.ev = tr.dataset.ev; paint(); } else if (tr) { ST.sel = +tr.dataset.pick; paint(); if (innerWidth <= 900) $('sigCard').scrollIntoView({ block: 'start' }); }
  else if ('close' in D && b.closest('.ov-h')) closeView();
  else if (b.closest('#nav,#mnav,.lnav') || b.id === 'mode') { if (D.v) openView(D.v); else { closeView(); mobile(D.m); } }
  else if (D.t && b.closest('#bt')) { ST.type = D.t; paint(); }
  else if (D.side) { H.S.side = D.side; H.showSide('ticket'); H.renderTicket(); mobile('order'); }
  else if (D.r && b.closest('#tkRisk')) sizeRisk(+D.r);
});
document.addEventListener('input', (e) => { if (e.target.id === 'bq') { ST.q = e.target.value; paint(); const q = $('bq'); q.focus(); q.setSelectionRange(ST.q.length, ST.q.length); } });
document.addEventListener('change', (e) => { if (e.target.id === 'bs') { ST.sort = e.target.value; paint(); } });
document.addEventListener('submit', (e) => { if (e.target.id !== 'conn') return; e.preventDefault(); const m = $('cM'); m.className = 'msg err'; m.textContent = 'Prototipe ini tidak bisa tersambung ke engine. Di aplikasi asli, kode dipasangkan di langkah ini.'; });
document.addEventListener('keydown', (e) => { if (e.target.matches('input,textarea,select') || !H) return; if (e.key === 'Escape' && ST.view && !document.querySelector('dialog[open]')) closeView(); if (e.key === '/' && ST.view === 'bots') { e.preventDefault(); $('bq').focus(); } });
addEventListener('resize', () => H && live_());

// ---------- titik sambung yang dipanggil terminal.js ----------
return {
  ask, sure, ticket, confirmOrder,
  range(hi, lo) { if (!H) return [hi, lo]; const v = [], sel = H.drawings().find((d) => d.ai); if (sel && H.S.view.offset < 40 && Math.abs(sel.a.p / hi - 1) < 0.2) v.push(sel.sl.p, sel.tp.p); const B = ST.show && bot(ST.show), r = B && ST.res[B.id]; if (r && r.open && B.sym === H.S.symbol && B.tf === H.S.tf) v.push(r.open.sl); return [Math.max(hi, ...v), Math.min(lo, ...v)]; },
  // titik masuk dan keluar bot di chart utama
  paint(x, g) { const B = ST.show && bot(ST.show), r = B && ST.res[B.id]; if (!r || B.sym !== H.S.symbol || B.tf !== H.S.tf || H.S.replay.state !== 'off') return; const b = H.bars();
    for (const t of r.T.concat(r.open || [])) { const i = OT.findBarIndex(b, t.t0); if (i < 0) continue; const px = g.xOf(i); if (px > -20 && px < g.plotW() + 20) mark(x, px, t.d > 0 ? g.yOf(b[i].l) + 5 : g.yOf(b[i].h) - 5, t.d, 6); if (t.t1) { const j = OT.findBarIndex(b, t.t1); if (j >= 0) exitDot(x, g.xOf(j), g.yOf(t.out), t.R); } }
    if (r.open) for (const [p, c, s] of [[r.open.px, '#93b4f5', `${B.name} entry`], [r.open.sl, '#f87171', `${B.name} SL`]]) { const y = Math.round(g.yOf(p)) + 0.5; g.line(0, y, g.plotW(), y, c, 1, [6, 4]); x.font = '600 11px system-ui'; x.textBaseline = 'middle'; x.fillStyle = '#0c0e13'; x.fillRect(6, y - 9, x.measureText(s).width + 8, 18); x.fillStyle = c; x.fillText(s, 10, y); } },
  side(p) { ST.side = p; if (!H) return; if (p === 'sigPane') { side.sig(); read(H.S.symbol).then(side.sig); } if (p === 'botPane') { side.bots(); live_(); } },
  symbol() { if (!H) return; if (ST.side === 'sigPane') read(H.S.symbol).then(side.sig); if (ST.show && bot(ST.show).sym !== H.S.symbol) { ST.show = null; if (ST.side === 'botPane') side.bots(); } },
  async start(h) {
    H = h; ST.dayEq = equity(); ST.w.res = 1; await Promise.all(H.S.instruments.map((i) => read(i.id))); await Promise.all(BOTS.map((B) => calc(B)));
    for (const B of BOTS) if (!live(B)) { ST.res[B.id].open = null; ST.frozen[B.id] = 1; }
    activity(); H.renderTicket(); paint(); nav(); let n = 0;
    setInterval(async () => { if (document.hidden) return; n++; const B = BOTS[n % BOTS.length]; await calc(B); if (n % 5 === 0 && ST.w.res && ST.w.disc) { await Promise.all(H.S.instruments.map((i) => read(i.id))); if (ST.side === 'sigPane' && !$('sigPane').contains(document.activeElement)) side.sig(); if (['signals', 'risk', 'events'].includes(ST.view) && !$('ov').contains(document.activeElement)) paint(); } if (dayLoss() >= RULES.hard && !ST.kill && BOTS.some(active)) { holdAll('Batas rugi harian'); H.toast('Batas rugi harian tercapai', 'Semua bot dihentikan. Posisinya tetap dijaga stop loss.', 'err'); } live_(); if ($('det').open && ST.det) mini($('detC'), bot(ST.det), ST.res[ST.det], innerWidth < 700 ? 50 : 110); }, 900);
  },
};
})();
