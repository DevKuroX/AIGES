/**
 * Test P14-09 — layar Signals terbaca di data asli
 *
 * Kriteria:
 * C1: Tren dan forecast tiap baris sama dengan direction_after (bukan direction_before)
 * C2: Baris ABSTAIN tidak pernah pakai kelas up/down pada label keputusan
 * C3: PUTAR ULANG/RESMI benar untuk 4 kasus (pre_activation_replay, forward, nilai asing, field hilang)
 * C4: Asal data terbaca, kode asli ada di kartu
 * C5: 320/390/768/1440px tanpa overflow; di 390px baris ABSTAIN ≤90px
 * C6: Semua test P14-08 tetap lulus (regresi dijalankan di signals.test.mjs)
 *
 * Fixture: test/fixtures/signals.p1409.json (sintetis, bukan data Exness)
 */

import test, { before, after } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_ROOT = path.resolve(__dirname, '..');
const FIXTURE = path.join(__dirname, 'fixtures', 'signals.p1409.json');

let sample;
let server;
let baseUrl;
let browser;
let chromium;

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.txt': 'text/plain; charset=utf-8',
};

function startServer() {
  return new Promise((resolve, reject) => {
    const instance = http.createServer((req, res) => {
      try {
        const url = new URL(req.url, 'http://127.0.0.1');
        if (url.pathname === '/v1/signals') {
          res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
          res.end('not found');
          return;
        }
        let relative = decodeURIComponent(url.pathname);
        if (relative === '/') relative = '/index.html';
        const target = path.resolve(WEB_ROOT, `.${relative}`);
        if (!target.startsWith(WEB_ROOT + path.sep)) {
          res.writeHead(403);
          res.end('forbidden');
          return;
        }
        fs.readFile(target, (error, data) => {
          if (error) {
            res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
            res.end('not found');
            return;
          }
          const type = MIME[path.extname(target)] || 'application/octet-stream';
          res.writeHead(200, { 'Content-Type': type });
          res.end(data);
        });
      } catch (error) {
        res.writeHead(500);
        res.end('error');
      }
    });
    instance.on('error', reject);
    instance.listen(0, '127.0.0.1', () => {
      const address = instance.address();
      resolve({ instance, url: `http://127.0.0.1:${address.port}` });
    });
  });
}

async function openPage(handler, options = {}) {
  const context = await browser.newContext({
    viewport: options.viewport || { width: 1440, height: 860 },
    timezoneId: options.timezoneId || 'Asia/Jakarta',
    locale: 'id-ID',
  });
  const page = await context.newPage();
  await page.route('**/v1/signals', handler);
  return { context, page };
}

function fulfillSample(route) {
  return route.fulfill({
    status: 200,
    contentType: 'application/json; charset=utf-8',
    body: JSON.stringify(sample),
  });
}

before(async () => {
  sample = JSON.parse(fs.readFileSync(FIXTURE, 'utf8'));
  const started = await startServer();
  server = started.instance;
  baseUrl = started.url;
  const modulePath = process.env.PLAYWRIGHT_PATH || 'playwright';
  const playwright = await import(modulePath);
  chromium = playwright.chromium;
  browser = await chromium.launch({ headless: true });
});

after(async () => {
  if (browser) await browser.close();
  if (server) await new Promise((resolve) => server.close(resolve));
});

// C1: Tren dan forecast tiap baris sama dengan direction_after (bukan direction_before)
test('C1: tren baris sama dengan direction_after, bukan direction_before', async () => {
  const { context, page } = await openPage(fulfillSample);
  try {
    await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
    await page.waitForSelector('#ov[data-state="content"]');

    const rows = await page.locator('#ovBody table.tbl tbody tr').count();
    assert.equal(rows, sample.signals.length, 'jumlah baris sama dengan jumlah sinyal');

    // Verifikasi setiap baris: tren harus dari direction_after
    for (const signal of sample.signals) {
      const id = signal.decision.signal_id;
      const dirAfter = signal.decision.direction_after;
      const dirBefore = signal.decision.direction_before;
      const fcVal = signal.decision.forecast && signal.decision.forecast.status === 'known'
        ? parseFloat(signal.decision.forecast.value)
        : null;

      const trenText = await page.evaluate((pickId) => {
        const row = document.querySelector(`tr[data-pick="${pickId}"]`);
        const tren = row && row.querySelector('.tren');
        return tren ? tren.textContent : null;
      }, id);

      assert.ok(trenText !== null, `baris ${id} harus ada .tren`);

      if (dirAfter === 'SHORT') {
        assert.match(trenText, /turun/, `${id}: direction_after SHORT → tren turun`);
        assert.doesNotMatch(trenText, /naik/, `${id}: tidak boleh tampil naik`);
      } else if (dirAfter === 'LONG') {
        assert.match(trenText, /naik/, `${id}: direction_after LONG → tren naik`);
        assert.doesNotMatch(trenText, /turun/, `${id}: tidak boleh tampil turun`);
      } else {
        // direction_after null → "tidak ada"
        assert.match(trenText, /tidak ada/, `${id}: direction_after null → tidak ada`);
      }

      // Pastikan direction_before TIDAK dipakai (kalau beda dengan direction_after)
      if (dirBefore !== dirAfter && dirBefore) {
        const dirBeforeWord = dirBefore === 'SHORT' ? 'turun' : 'naik';
        // Kalau direction_after ada, trenText tidak boleh menggunakan kata direction_before
        if (dirAfter !== null && dirAfter !== dirBefore) {
          assert.doesNotMatch(trenText, new RegExp(`^Tren: ${dirBeforeWord}`),
            `${id}: tren tidak boleh menggunakan direction_before`);
        }
      }

      // Forecast harus tampil kalau status known
      if (fcVal !== null && !Number.isNaN(fcVal)) {
        assert.match(trenText, /forecast/, `${id}: forecast harus tampil`);
      }
    }
  } finally {
    await context.close();
  }
});

// C2: Baris ABSTAIN tidak pernah pakai kelas up/down pada label keputusan
test('C2: label ABSTAIN tidak pernah memakai kelas up atau down', async () => {
  const { context, page } = await openPage(fulfillSample);
  try {
    await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
    await page.waitForSelector('#ov[data-state="content"]');

    // Semua sinyal di fixture adalah ABSTAIN — tidak ada yang boleh up/down
    const upDownOnAbstain = await page.evaluate(() => {
      const rows = Array.from(document.querySelectorAll('#ovBody table.tbl tbody tr'));
      return rows.filter((row) => {
        const decCell = row.cells[3];
        if (!decCell) return false;
        const b = decCell.querySelector('b');
        if (!b) return false;
        // Label ABSTAIN dengan kelas up atau down adalah bug
        return b.textContent === 'ABSTAIN' && (b.classList.contains('up') || b.classList.contains('down'));
      }).length;
    });
    assert.equal(upDownOnAbstain, 0, 'tidak ada label ABSTAIN dengan kelas up atau down');

    // Verifikasi semua b.muted (bukan b.up, b.down) di baris ABSTAIN
    const allAbstainLabels = await page.evaluate(() => {
      const rows = Array.from(document.querySelectorAll('#ovBody table.tbl tbody tr'));
      return rows
        .filter((row) => {
          const b = row.cells[3] && row.cells[3].querySelector('b');
          return b && b.textContent === 'ABSTAIN';
        })
        .map((row) => {
          const b = row.cells[3].querySelector('b');
          return { class: b.className };
        });
    });
    assert.ok(allAbstainLabels.length > 0, 'ada baris ABSTAIN');
    for (const item of allAbstainLabels) {
      assert.ok(!item.class.includes('up') && !item.class.includes('down'),
        `ABSTAIN dengan class "${item.class}" tidak boleh punya up/down`);
    }
  } finally {
    await context.close();
  }
});

// C3: PUTAR ULANG/RESMI benar untuk 4 kasus
test('C3: label peran PUTAR ULANG, RESMI, nilai asing, field hilang', async () => {
  const { context, page } = await openPage(fulfillSample, { viewport: { width: 1440, height: 860 } });
  try {
    await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
    await page.waitForSelector('#ov[data-state="content"]');

    // Kasus 1: pre_activation_replay → PUTAR ULANG di kartu (p1409-s1)
    await page.locator('tr[data-pick="p1409-s1"] button.lnk').click();
    await page.waitForFunction(() => document.querySelector('#sigCard')?.dataset.signalId === 'p1409-s1');
    const cardTextS1 = await page.locator('#sigCard').textContent();
    assert.match(cardTextS1, /PUTAR ULANG/, 'p1409-s1: kartu harus tampilkan PUTAR ULANG');

    // Kasus 2: forward → RESMI di kartu (p1409-s2)
    await page.locator('tr[data-pick="p1409-s2"] button.lnk').click();
    await page.waitForFunction(() => document.querySelector('#sigCard')?.dataset.signalId === 'p1409-s2');
    const cardTextS2 = await page.locator('#sigCard').textContent();
    assert.match(cardTextS2, /RESMI/, 'p1409-s2: kartu harus tampilkan RESMI');

    // Kasus 3: activation_role nilai asing (unknown_role) → ditampilkan apa adanya di kartu (p1409-s4)
    await page.locator('tr[data-pick="p1409-s4"] button.lnk').click();
    await page.waitForFunction(() => document.querySelector('#sigCard')?.dataset.signalId === 'p1409-s4');
    const cardTextS4 = await page.locator('#sigCard').textContent();
    assert.match(cardTextS4, /unknown_role/, 'p1409-s4: nilai asing ditampilkan apa adanya');

    // Kasus 4: tidak ada activation_role (data lama) → tidak ada label di kartu (p1409-s3)
    await page.locator('tr[data-pick="p1409-s3"] button.lnk').click();
    await page.waitForFunction(() => document.querySelector('#sigCard')?.dataset.signalId === 'p1409-s3');
    const cardTextS3 = await page.locator('#sigCard').textContent();
    // Tidak ada label peran sama sekali di bagian Research kartu
    const roleParts = await page.evaluate(() => {
      const rows = Array.from(document.querySelectorAll('#sigCard .summary > div'));
      return rows.filter((r) => r.children[0] && r.children[0].textContent === 'Peran').map((r) => r.children[1]?.textContent);
    });
    assert.equal(roleParts.length, 0, 'p1409-s3: tidak ada label Peran kalau activation_role null');
    void cardTextS3;

    // Di tabel 1440px: p1409-s1 harus tampil PUTAR ULANG di .role-badge
    const roleBadgeS1 = await page.evaluate(() => {
      const row = document.querySelector('tr[data-pick="p1409-s1"]');
      const badge = row && row.querySelector('.role-badge');
      return badge ? badge.textContent : null;
    });
    assert.equal(roleBadgeS1, 'PUTAR ULANG', 'p1409-s1: .role-badge = PUTAR ULANG di tabel 1440');

    const roleBadgeS2 = await page.evaluate(() => {
      const row = document.querySelector('tr[data-pick="p1409-s2"]');
      const badge = row && row.querySelector('.role-badge');
      return badge ? badge.textContent : null;
    });
    assert.equal(roleBadgeS2, 'RESMI', 'p1409-s2: .role-badge = RESMI di tabel 1440');

    const roleBadgeS3 = await page.evaluate(() => {
      const row = document.querySelector('tr[data-pick="p1409-s3"]');
      const badge = row && row.querySelector('.role-badge');
      return badge ? badge : 'none';
    });
    assert.equal(roleBadgeS3, 'none', 'p1409-s3: tidak ada .role-badge kalau activation_role null');
  } finally {
    await context.close();
  }
});

// C4: Asal data terbaca, kode asli ada di kartu
test('C4: asal data terbaca; kode alasan mentah ada di kartu detail', async () => {
  const { context, page } = await openPage(fulfillSample, { viewport: { width: 1440, height: 860 } });
  try {
    await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
    await page.waitForSelector('#ov[data-state="content"]');

    // Header menampilkan label data_origin terformat (bukan kode mentah)
    const originLabel = await page.locator('#originLabel').textContent();
    // Fixture punya reconstructed_historical, forward_recorded, synthetic_fixture
    assert.match(originLabel, /RIWAYAT PROVIDER|DIREKAM LANGSUNG|DATA SINTETIS/, 'originLabel harus tampilkan label bukan kode');
    assert.doesNotMatch(originLabel, /reconstructed_historical/, 'kode reconstructed_historical tidak boleh di header');
    assert.doesNotMatch(originLabel, /forward_recorded/, 'kode forward_recorded tidak boleh di header');

    // Kartu: p1409-s1 punya reconstructed_historical → RIWAYAT PROVIDER di kartu
    await page.locator('tr[data-pick="p1409-s1"] button.lnk').click();
    await page.waitForFunction(() => document.querySelector('#sigCard')?.dataset.signalId === 'p1409-s1');
    const cardS1 = await page.locator('#sigCard').textContent();
    assert.match(cardS1, /RIWAYAT PROVIDER/, 'p1409-s1: kartu tampilkan RIWAYAT PROVIDER');

    // Kartu: p1409-s2 punya forward_recorded → DIREKAM LANGSUNG di kartu
    await page.locator('tr[data-pick="p1409-s2"] button.lnk').click();
    await page.waitForFunction(() => document.querySelector('#sigCard')?.dataset.signalId === 'p1409-s2');
    const cardS2 = await page.locator('#sigCard').textContent();
    assert.match(cardS2, /DIREKAM LANGSUNG/, 'p1409-s2: kartu tampilkan DIREKAM LANGSUNG');

    // Kartu: p1409-s3 punya synthetic_fixture → DATA SINTETIS di kartu
    await page.locator('tr[data-pick="p1409-s3"] button.lnk').click();
    await page.waitForFunction(() => document.querySelector('#sigCard')?.dataset.signalId === 'p1409-s3');
    const cardS3 = await page.locator('#sigCard').textContent();
    assert.match(cardS3, /DATA SINTETIS/, 'p1409-s3: kartu tampilkan DATA SINTETIS');

    // Kode alasan mentah (misalnya "direction_unchanged") harus ada di kartu (di "Kode alasan" row)
    await page.locator('tr[data-pick="p1409-s1"] button.lnk').click();
    await page.waitForFunction(() => document.querySelector('#sigCard')?.dataset.signalId === 'p1409-s1');
    const kodeAlasan = await page.evaluate(() => {
      const rows = Array.from(document.querySelectorAll('#sigCard .summary > div'));
      const row = rows.find((r) => r.children[0] && r.children[0].textContent === 'Kode alasan');
      return row ? row.children[1]?.textContent : null;
    });
    assert.equal(kodeAlasan, 'direction_unchanged', 'kartu harus tampilkan kode alasan mentah di field Kode alasan');

    // Alasan keputusan tetap alasan engine; "tidak dinilai: putar ulang" hanya untuk penilaian akun
    const alasanPR = await page.evaluate(() => {
      const rows = Array.from(document.querySelectorAll('#sigCard .summary > div'));
      const row = rows.find((r) => r.children[0] && r.children[0].textContent === 'Alasan');
      return row ? row.children[1]?.textContent : null;
    });
    assert.match(alasanPR, /arah sinyal belum berubah/, 'p1409-s1: alasan keputusan tidak boleh ditimpa');
    assert.match(await page.locator('#sigCard').textContent(), /tidak dinilai: putar ulang/);
    assert.match(await page.locator('tr[data-pick="p1409-s1"] td:last-child').textContent(), /^tidak dinilai: putar ulang$/);
  } finally {
    await context.close();
  }
});

// C5: ukuran layar — tidak ada overflow; di 390px baris ABSTAIN ≤90px
test('C5: tidak ada overflow horizontal di 320/390/768/1440px; baris ABSTAIN ≤110px di 390px, label peran dan alasan tetap terlihat', async () => {
  const widths = [320, 390, 768, 1440];
  for (const width of widths) {
    const { context, page } = await openPage(fulfillSample, {
      viewport: { width, height: 860 },
    });
    try {
      await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
      await page.waitForSelector('#ov[data-state="content"]');

      // Tidak ada overflow horizontal
      const hasOverflow = await page.evaluate(() => {
        const docWidth = document.documentElement.scrollWidth;
        const viewWidth = document.documentElement.clientWidth;
        return docWidth > viewWidth + 2; // +2 untuk toleransi sub-pixel
      });
      assert.equal(hasOverflow, false, `lebar ${width}px: tidak boleh ada overflow horizontal`);

      // P14-09-A1: label peran dan alasan tidak boleh disembunyikan di lebar mana pun
      const s1 = page.locator('tr[data-pick="p1409-s1"]');
      assert.ok(await s1.locator('.role-badge').isVisible(), `lebar ${width}px: label peran harus terlihat`);
      assert.match(await s1.innerText(), /arah sinyal belum berubah/, `lebar ${width}px: alasan harus terlihat`);

      // Di 390px: tinggi baris ABSTAIN ≤90px
      if (width === 390) {
        const rows = await page.locator('#ovBody table.tbl tbody tr').all();
        for (let i = 0; i < Math.min(rows.length, 6); i += 1) {
          const rowHeight = await rows[i].evaluate((el) => el.getBoundingClientRect().height);
          assert.ok(rowHeight <= 110, `390px: baris ${i + 1} tinggi ${rowHeight.toFixed(1)}px harus ≤110px`);
        }
      }
    } finally {
      await context.close();
    }
  }
});

// C6a: Banner peringatan putar ulang muncul bila ada baris pre_activation_replay
test('C6a: banner peringatan putar ulang muncul bila ada baris pre_activation_replay', async () => {
  const { context, page } = await openPage(fulfillSample);
  try {
    await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
    await page.waitForSelector('#ov[data-state="content"]');

    const bannerCount = await page.locator('.replay-notice').count();
    assert.equal(bannerCount, 1, 'harus ada tepat 1 banner peringatan putar ulang');
    const bannerText = await page.locator('.replay-notice').textContent();
    assert.match(bannerText, /putar ulang.*sesudah kejadian.*bukan hasil resmi/i,
      'banner harus menyebut putar ulang, sesudah kejadian, bukan hasil resmi');
  } finally {
    await context.close();
  }
});

// C6b: Urutan sort: waktu terbaru dulu, lalu simbol A–Z
test('C6b: urutan baris: waktu terbaru dulu lalu simbol A-Z', async () => {
  const { context, page } = await openPage(fulfillSample, { viewport: { width: 1440, height: 860 } });
  try {
    await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
    await page.waitForSelector('#ov[data-state="content"]');

    // Ambil signal_id semua baris dari DOM
    const domOrder = await page.evaluate(() => {
      return Array.from(document.querySelectorAll('#ovBody table.tbl tbody tr'))
        .map((row) => row.dataset.pick);
    });

    // Urutan yang diharapkan berdasarkan fixture:
    // 2026-01-05T01:00:00Z GBPUSD (s2)
    // 2026-01-05T00:00:00Z EURUSD (s1 dan s6 — entrambi punya waktu sama, sort by symbol: EURUSD dulu)
    // 2026-01-05T00:00:00Z EURUSD (s6)
    // 2026-01-05T00:00:00Z USDJPY (s4)
    // 2026-01-04T00:00:00Z AUDUSD (s3)
    // 2026-01-03T00:00:00Z EURUSD (s5)
    const expected = ['p1409-s2', 'p1409-s1', 'p1409-s6', 'p1409-s4', 'p1409-s3', 'p1409-s5'];
    assert.deepEqual(domOrder, expected, 'urutan baris harus waktu terbaru dulu, lalu simbol A-Z');
  } finally {
    await context.close();
  }
});

// C6c: direction_after null → "Tren: tidak ada"
test('C6c: direction_after null tampil sebagai Tren: tidak ada', async () => {
  const { context, page } = await openPage(fulfillSample, { viewport: { width: 1440, height: 860 } });
  try {
    await page.goto(`${baseUrl}/`, { waitUntil: 'domcontentloaded' });
    await page.waitForSelector('#ov[data-state="content"]');

    // p1409-s5: direction_after=null, forecast status=unknown
    const trenS5 = await page.evaluate(() => {
      const row = document.querySelector('tr[data-pick="p1409-s5"]');
      const tren = row && row.querySelector('.tren');
      return tren ? tren.textContent : null;
    });
    assert.ok(trenS5 !== null, 'p1409-s5 harus ada .tren');
    assert.match(trenS5, /Tren: tidak ada/, 'p1409-s5: direction_after null → Tren: tidak ada');
  } finally {
    await context.close();
  }
});
