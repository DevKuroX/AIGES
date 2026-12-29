import test, { before, after } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_ROOT = path.resolve(__dirname, '..');
const FIXTURE = path.join(__dirname, 'fixtures', 'signals.sample.json');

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
          res.writeHead(404, {'Content-Type': 'text/plain; charset=utf-8'});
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
            res.writeHead(404, {'Content-Type': 'text/plain; charset=utf-8'});
            res.end('not found');
            return;
          }
          const type = MIME[path.extname(target)] || 'application/octet-stream';
          res.writeHead(200, {'Content-Type': type});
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
      resolve({instance, url: `http://127.0.0.1:${address.port}`});
    });
  });
}

async function openPage(handler, options = {}) {
  const context = await browser.newContext({
    viewport: options.viewport || {width: 1440, height: 860},
    timezoneId: options.timezoneId || 'Asia/Jakarta',
    locale: 'id-ID',
  });
  const page = await context.newPage();
  const requests = [];
  page.on('request', (request) => requests.push(request.url()));
  await page.route('**/v1/signals', handler);
  return {context, page, requests};
}

function fulfillSample(route) {
  return route.fulfill({
    status: 200,
    contentType: 'application/json; charset=utf-8',
    body: JSON.stringify(sample),
  });
}

async function summaryValue(page, label, root = '#sigCard') {
  return page.evaluate(({label, root}) => {
    const rows = Array.from(document.querySelectorAll(`${root} .summary > div`));
    const row = rows.find((element) => element.children[0] && element.children[0].textContent === label);
    return row && row.children[1] ? row.children[1].textContent : null;
  }, {label, root});
}

before(async () => {
  sample = JSON.parse(fs.readFileSync(FIXTURE, 'utf8'));
  const started = await startServer();
  server = started.instance;
  baseUrl = started.url;
  const modulePath = process.env.PLAYWRIGHT_PATH || 'playwright';
  const playwright = await import(modulePath);
  chromium = playwright.chromium;
  browser = await chromium.launch({headless: true});
});

after(async () => {
  if (browser) await browser.close();
  if (server) await new Promise((resolve) => server.close(resolve));
});

test('content: 65 decision rows, 4 candidate cards with exact prices, 16 account assessments with reasons', async () => {
  const {context, page, requests} = await openPage(fulfillSample);
  try {
    await page.goto(`${baseUrl}/`, {waitUntil: 'domcontentloaded'});
    await page.waitForSelector('#ov[data-state="content"]');

    const rows = await page.locator('#ovBody table.tbl tbody tr').count();
    assert.equal(rows, 65, '65 decision rows');
    assert.match(await page.locator('#originLabel').textContent(), /DATA SINTETIS/);
    assert.equal(await page.locator('#mode').textContent(), 'DEMO');

    await page.evaluate(() => { document.getElementById('ov').scrollTop = 500; });
    await page.locator('#navSignals').click();
    assert.equal(await page.evaluate(() => document.getElementById('ov').scrollTop), 0);

    const abstain = sample.signals.find((signal) => signal.decision.decision.startsWith('ABSTAIN'));
    await page.locator(`tr[data-pick="${abstain.decision.signal_id}"] button.lnk`).click();
    await page.waitForFunction((signalId) => document.querySelector('#sigCard')?.dataset.signalId === signalId, abstain.decision.signal_id);
    assert.equal((await page.locator('#sigCard .sig .top .d').textContent()).trim(), 'ABSTAIN');
    assert.match(await page.locator('#sigCard').textContent(), /kalender timeout belum mencakup tanggal ini/);
    assert.equal(await page.locator('#ovBody .msg.err').count(), 0);

    const candidates = sample.signals.filter((signal) => signal.decision.decision === 'SIGNAL_CANDIDATE');
    assert.equal(candidates.length, 4);

    let allowCount = 0;
    let rejectCount = 0;
    let assessmentCount = 0;
    const collectedReasons = [];

    for (const signal of candidates) {
      const id = signal.decision.signal_id;
      const candidate = signal.decision.candidate;
      await page.locator(`tr[data-pick="${id}"] button.lnk`).click();
      await page.waitForFunction((signalId) => {
        const card = document.querySelector('#sigCard');
        return card && card.dataset.signalId === signalId;
      }, id);

      const card = page.locator('#sigCard');
      assert.equal((await card.locator('.sig .top .d').textContent()).trim(), candidate.direction);
      assert.equal((await card.locator('.sig .top .bg').textContent()).trim(), 'RESEARCH');
      assert.equal(await summaryValue(page, 'Entry limit'), candidate.entry_limit_price);
      assert.equal(await summaryValue(page, 'Zona entry'), `${candidate.entry_zone_low} s.d. ${candidate.entry_zone_high}`);
      assert.equal(await summaryValue(page, 'Stop loss'), candidate.stop_loss);
      assert.equal(await summaryValue(page, 'Exit kind'), candidate.exit_kind);
      assert.equal(await summaryValue(page, 'Take profit'), 'tidak ada');
      assert.equal(await summaryValue(page, 'Net RR'), 'tidak ada');
      const cardJson = JSON.parse(signal.accounts[0].signal_card_json);
      assert.equal(await summaryValue(page, 'Timeout (detik)'), String(cardJson.exit.timeout_seconds.value));
      assert.match(await card.textContent(), /exit_kind_signal_reversal_has_no_fixed_tp/);
      assert.match(await card.textContent(), /exit_kind_signal_reversal_replaces_net_rr_with_od21_substitute/);

      const assessments = card.locator('[data-assessment="true"]');
      const count = await assessments.count();
      assert.equal(count, 4, 'four account assessments per candidate');
      const groups = card.locator('[data-trial-group]');
      assert.equal(await groups.count(), 2, 'two trial groups in card');
      assert.deepEqual(
        await groups.locator(':scope > .lbl').allTextContents(),
        ['Swap penuh (konfigurasi utama)', 'Swap nol (eksploratif)'],
        'card trial titles in full-first order',
      );
      assert.deepEqual(
        await groups.evaluateAll((elements) => elements.map((element) => element.dataset.trialGroup)),
        ['full', 'zero'],
        'card trial kinds in full-first order',
      );
      const groupHashes = await groups.evaluateAll((elements) => elements.map((element) => element.dataset.trialHash));
      for (let groupIndex = 0; groupIndex < 2; groupIndex += 1) {
        const group = groups.nth(groupIndex);
        const groupAssessments = group.locator('[data-assessment="true"]');
        assert.equal(await groupAssessments.count(), 2, 'two account assessments per trial group');
        for (let index = 0; index < 2; index += 1) {
          const assessment = groupAssessments.nth(index);
          assert.equal(await assessment.getAttribute('data-trial-hash'), groupHashes[groupIndex]);
          assert.equal(await assessment.getAttribute('data-trial-kind'), groupIndex === 0 ? 'full' : 'zero');
        }
        const groupText = await group.textContent();
        if (groupIndex === 0) {
          assert.match(groupText, /REJECT/);
          assert.match(groupText, /swap unit 'account_currency_per_lot_per_night' is unverified/);
        } else {
          assert.match(groupText, /ALLOW/);
          assert.match(groupText, /passed all Tier-1 limits/);
        }
      }
      assert.ok(await assessments.evaluateAll((elements) => elements.every((element) => element.closest('[data-trial-group]'))), 'every assessment sits under a trial heading');
      assert.deepEqual(
        await card.locator('[data-trial-group]').evaluateAll((elements) => elements.map((element) => element.dataset.trialHash)),
        [Object.keys(sample.trials).find((hash) => sample.trials[hash].swap_mode === 'full'), Object.keys(sample.trials).find((hash) => sample.trials[hash].swap_mode === 'zero')],
        'card group hashes follow trial metadata',
      );

      const listGroups = page.locator(`tr[data-pick="${id}"] [data-trial-group]`);
      assert.equal(await listGroups.count(), 2, 'two trial groups in list row');
      assert.deepEqual(
        await listGroups.evaluateAll((elements) => elements.map((element) => element.dataset.trialGroup)),
        ['full', 'zero'],
        'list trial kinds in full-first order',
      );
      assert.deepEqual(
        await listGroups.locator(':scope > .lbl').allTextContents(),
        ['Swap penuh (konfigurasi utama)', 'Swap nol (eksploratif)'],
        'list trial titles in full-first order',
      );
      for (let groupIndex = 0; groupIndex < 2; groupIndex += 1) {
        const lines = await listGroups.nth(groupIndex).evaluate((element) => Array.from(element.children)
          .filter((child) => !child.classList.contains('lbl'))
          .map((child) => child.textContent));
        assert.equal(lines.length, 2, 'two account lines per trial group in list');
        assert.match(lines[0], groupIndex === 0 ? /REJECT/ : /ALLOW/);
        assert.match(lines[1], groupIndex === 0 ? /REJECT/ : /ALLOW/);
      }

      for (let index = 0; index < count; index += 1) {
        const assessment = assessments.nth(index);
        const decision = await assessment.getAttribute('data-risk-decision');
        if (decision === 'ALLOW') allowCount += 1;
        if (decision === 'REJECT') rejectCount += 1;
        assessmentCount += 1;
        assert.match(await assessment.textContent(), /USD/);
      }
      const reasonsText = await card.textContent();
      assert.match(reasonsText, /passed all Tier-1 limits/);
      assert.match(reasonsText, /swap unit 'account_currency_per_lot_per_night' is unverified/);
      collectedReasons.push(reasonsText);
    }

    assert.equal(assessmentCount, 16);
    assert.equal(allowCount, 8);
    assert.equal(rejectCount, 8);
    assert.equal(collectedReasons.length, 4);
    assert.ok(requests.every((url) => url.startsWith(baseUrl)), 'all requests are same-origin');
    assert.ok(!requests.some((url) => url.includes('signals.sample.json')), 'product does not fetch sample fixture');
  } finally {
    await context.close();
  }
});

test('states: loading, empty, failed, disconnected, content', async () => {
  // Loading
  {
    let release;
    const gate = new Promise((resolve) => { release = resolve; });
    let markSeen;
    const seen = new Promise((resolve) => { markSeen = resolve; });
    const {context, page} = await openPage(async (route) => {
      markSeen();
      await gate;
      await fulfillSample(route);
    });
    try {
      const requestPromise = page.waitForRequest('**/v1/signals');
      await page.goto(`${baseUrl}/`, {waitUntil: 'domcontentloaded'});
      await requestPromise;
      await seen;
      assert.equal(await page.locator('#ov').getAttribute('data-state'), 'loading');
      assert.match(await page.locator('#ovBody .empty').textContent(), /Menyiapkan keputusan EWMAC/);
      release();
      await page.waitForSelector('#ov[data-state="content"]');
      assert.equal(await page.locator('#ovBody table.tbl tbody tr').count(), 65);
    } finally {
      await context.close();
    }
  }

  // Empty
  {
    const emptyPayload = {api_version: sample.api_version, generated_at: sample.generated_at, signals: []};
    const {context, page} = await openPage((route) => route.fulfill({
      status: 200,
      contentType: 'application/json; charset=utf-8',
      body: JSON.stringify(emptyPayload),
    }));
    try {
      await page.goto(`${baseUrl}/`, {waitUntil: 'domcontentloaded'});
      await page.waitForSelector('#ov[data-state="empty"]');
      assert.match(await page.locator('#ovBody .empty').textContent(), /Engine belum mengirim keputusan sinyal/);
      assert.equal(await page.locator('#ovBody table.tbl tbody tr').count(), 0);
      assert.match(await page.locator('#originLabel').textContent(), /tidak ada/);
    } finally {
      await context.close();
    }
  }

  // Failed then retry succeeds
  {
    let attempts = 0;
    const {context, page} = await openPage(async (route) => {
      attempts += 1;
      if (attempts === 1) {
        await route.fulfill({status: 500, contentType: 'text/plain; charset=utf-8', body: 'server error'});
      } else {
        await fulfillSample(route);
      }
    });
    try {
      await page.goto(`${baseUrl}/`, {waitUntil: 'domcontentloaded'});
      await page.waitForSelector('#ov[data-state="failed"]');
      assert.match(await page.locator('#ovBody .msg.err').textContent(), /Keputusan sinyal gagal dimuat/);
      assert.equal(await page.locator('#ovBody table.tbl tbody tr').count(), 0);
      await page.locator('#ovBody button.act', {hasText: 'Coba lagi'}).click();
      await page.waitForSelector('#ov[data-state="content"]');
      assert.equal(attempts, 2);
      assert.equal(await page.locator('#ovBody table.tbl tbody tr').count(), 65);
    } finally {
      await context.close();
    }
  }

  // Disconnected with no previous data, then retry succeeds
  {
    let attempts = 0;
    const {context, page} = await openPage(async (route) => {
      attempts += 1;
      if (attempts === 1) await route.abort('failed');
      else await fulfillSample(route);
    });
    try {
      await page.goto(`${baseUrl}/`, {waitUntil: 'domcontentloaded'});
      await page.waitForSelector('#ov[data-state="disconnected"]');
      assert.equal(await page.locator('#mode').textContent(), 'OFFLINE');
      assert.match(await page.locator('#ovBody .msg.err').textContent(), /Engine terputus/);
      assert.match(await page.locator('#ovBody .msg.err').textContent(), /Belum ada data terakhir/);
      await page.locator('#ovBody button.act', {hasText: 'Coba lagi'}).click();
      await page.waitForSelector('#ov[data-state="content"]');
      assert.equal(await page.locator('#mode').textContent(), 'DEMO');
    } finally {
      await context.close();
    }
  }

  // Disconnected after content keeps last data and timestamp, then reconnects online
  {
    const {context, page} = await openPage(fulfillSample);
    try {
      await page.goto(`${baseUrl}/`, {waitUntil: 'domcontentloaded'});
      await page.waitForSelector('#ov[data-state="content"]');
      assert.equal(await page.locator('#ovBody table.tbl tbody tr').count(), 65);
      await page.evaluate(() => window.dispatchEvent(new Event('offline')));
      await page.waitForSelector('#ov[data-state="disconnected"]');
      assert.equal(await page.locator('#mode').textContent(), 'OFFLINE');
      const message = await page.locator('#ovBody .msg.err').textContent();
      assert.match(message, /Engine terputus/);
      assert.match(message, /Data terakhir/);
      assert.equal(await page.locator('#ovBody table.tbl tbody tr').count(), 65);
      await page.evaluate(() => window.dispatchEvent(new Event('online')));
      await page.waitForSelector('#ov[data-state="content"]');
      assert.equal(await page.locator('#mode').textContent(), 'DEMO');
    } finally {
      await context.close();
    }
  }
});

test('trials: unknown hash, missing trials, and unknown swap_mode never guess', async () => {
  const candidateOf = (data) => data.signals.find((signal) => signal.decision.decision === 'SIGNAL_CANDIDATE');
  const openAltered = async (altered) => {
    const opened = await openPage((route) => route.fulfill({
      status: 200,
      contentType: 'application/json; charset=utf-8',
      body: JSON.stringify(altered),
    }));
    await opened.page.goto(`${baseUrl}/`, {waitUntil: 'domcontentloaded'});
    await opened.page.waitForSelector('#ov[data-state="content"]');
    const candidate = candidateOf(altered);
    await opened.page.locator(`tr[data-pick="${candidate.decision.signal_id}"] button.lnk`).click();
    await opened.page.waitForFunction((signalId) => document.querySelector('#sigCard')?.dataset.signalId === signalId, candidate.decision.signal_id);
    return opened;
  };

  // 1. Hash not present in trials.
  {
    const altered = structuredClone(sample);
    const candidate = candidateOf(altered);
    const unknownHash = 'deadbeef' + '0'.repeat(56);
    candidate.accounts[0].trial_hash_sha256 = unknownHash;
    const {context, page} = await openAltered(altered);
    try {
      const groups = page.locator('#sigCard [data-trial-group]');
      assert.equal(await groups.count(), 3, 'full, zero, and unknown groups');
      assert.deepEqual(
        await groups.evaluateAll((elements) => elements.map((element) => element.dataset.trialGroup)),
        ['full', 'zero', 'unknown'],
      );
      const unknown = groups.nth(2);
      assert.equal((await unknown.locator(':scope > .lbl').textContent()).trim(), 'Trial tidak dikenal · deadbeef');
      assert.equal(await unknown.getAttribute('data-trial-known'), 'false');
      assert.equal(await unknown.locator('[data-assessment="true"]').count(), 1);
      assert.equal(await unknown.locator('[data-assessment="true"]').getAttribute('data-trial-hash'), unknownHash);
      assert.ok(await page.locator('#sigCard [data-assessment="true"]').evaluateAll((elements) => elements.every((element) => element.closest('[data-trial-group]'))));
    } finally {
      await context.close();
    }
  }

  // 2. trials field missing entirely.
  {
    const altered = structuredClone(sample);
    delete altered.trials;
    const {context, page} = await openAltered(altered);
    try {
      const groups = page.locator('#sigCard [data-trial-group]');
      assert.equal(await groups.count(), 2, 'two unknown trial groups from two hashes');
      assert.deepEqual(
        await groups.evaluateAll((elements) => elements.map((element) => element.dataset.trialGroup)),
        ['unknown', 'unknown'],
      );
      assert.deepEqual(
        await groups.locator(':scope > .lbl').allTextContents(),
        ['Trial tidak dikenal · dff97e75', 'Trial tidak dikenal · 1f8b6aad'],
      );
      assert.ok(await groups.evaluateAll((elements) => elements.every((element) => element.dataset.trialKnown === 'false')));
      const cardText = await page.locator('#sigCard').textContent();
      assert.ok(!cardText.includes('Swap penuh (konfigurasi utama)'));
      assert.ok(!cardText.includes('Swap nol (eksploratif)'));
      assert.equal(await page.locator('#sigCard [data-assessment="true"]').count(), 4);
      assert.ok(await page.locator('#sigCard [data-assessment="true"]').evaluateAll((elements) => elements.every((element) => element.closest('[data-trial-group]'))));
    } finally {
      await context.close();
    }
  }

  // 3. swap_mode unknown.
  {
    const altered = structuredClone(sample);
    const zeroHash = Object.keys(altered.trials).find((hash) => altered.trials[hash].swap_mode === 'zero');
    altered.trials[zeroHash].swap_mode = 'partial';
    const {context, page} = await openAltered(altered);
    try {
      const groups = page.locator('#sigCard [data-trial-group]');
      assert.equal(await groups.count(), 2, 'full plus unknown swap_mode group');
      assert.deepEqual(
        await groups.evaluateAll((elements) => elements.map((element) => element.dataset.trialGroup)),
        ['full', 'unknown'],
      );
      const unknown = groups.nth(1);
      assert.equal((await unknown.locator(':scope > .lbl').textContent()).trim(), 'Trial tidak dikenal · dff97e75');
      assert.equal(await unknown.locator('[data-assessment="true"]').count(), 2);
      const cardText = await page.locator('#sigCard').textContent();
      assert.ok(!cardText.includes('Swap nol (eksploratif)'), 'unknown swap_mode is not guessed as zero');
      assert.match(cardText, /Swap penuh \(konfigurasi utama\)/);
      const listGroups = page.locator(`tr[data-pick="${candidateOf(altered).decision.signal_id}"] [data-trial-group]`);
      assert.deepEqual(
        await listGroups.evaluateAll((elements) => elements.map((element) => element.dataset.trialGroup)),
        ['full', 'unknown'],
      );
    } finally {
      await context.close();
    }
  }
});

test('security: <img onerror> in reason fields is inserted as text and not executed', async () => {
  const payload = '<img src=x onerror="window.__xss=1">';
  const altered = structuredClone(sample);
  altered.signals[0].decision.reason = payload;
  const candidate = altered.signals.find((signal) => signal.decision.decision === 'SIGNAL_CANDIDATE');
  candidate.accounts[0].reasons = [payload];
  const zeroHash = Object.keys(altered.trials).find((hash) => altered.trials[hash].swap_mode === 'zero');
  altered.trials[zeroHash].swap_mode = payload;
  candidate.accounts[1].trial_hash_sha256 = payload;
  const card = JSON.parse(candidate.accounts[0].signal_card_json);
  card.exit.take_profit.reason = payload;
  candidate.accounts[0].signal_card_json = JSON.stringify(card);

  const {context, page} = await openPage((route) => route.fulfill({
    status: 200,
    contentType: 'application/json; charset=utf-8',
    body: JSON.stringify(altered),
  }));
  try {
    await page.goto(`${baseUrl}/`, {waitUntil: 'domcontentloaded'});
    await page.waitForSelector('#ov[data-state="content"]');
    const state = await page.evaluate(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50));
      return {
        xss: window.__xss,
        images: document.querySelectorAll('#ovBody img').length,
        text: document.getElementById('ovBody').textContent,
      };
    });
    assert.equal(state.xss, undefined, 'payload did not execute');
    assert.equal(state.images, 0, 'no img element was created');
    assert.ok(state.text.includes(payload), 'payload is displayed as text');
    assert.ok(state.text.includes('<img src'), 'hash payload is displayed only as truncated text');
  } finally {
    await context.close();
  }
});

test('timezone: local time default, UTC option changes times, keyboard selection works', async () => {
  const {context, page} = await openPage(fulfillSample, {timezoneId: 'Asia/Jakarta'});
  try {
    await page.goto(`${baseUrl}/`, {waitUntil: 'domcontentloaded'});
    await page.waitForSelector('#ov[data-state="content"]');
    assert.match(await page.locator('#ovBody table.tbl thead').textContent(), /Tanggal \(lokal\)/);
    const localDate = await page.locator('#ovBody table.tbl tbody tr').first().locator('td').nth(1).textContent();
    assert.match(localDate, /07[.:]00/);
    assert.match(await page.locator('#ovS').textContent(), /Asia\/Jakarta/);

    const utcButton = page.locator('#tz button[data-tz="utc"]');
    await utcButton.focus();
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => document.querySelector('#tz button[data-tz="utc"]')?.getAttribute('aria-pressed') === 'true');
    assert.match(await page.locator('#ovBody table.tbl thead').textContent(), /Tanggal \(UTC\)/);
    const utcDate = await page.locator('#ovBody table.tbl tbody tr').first().locator('td').nth(1).textContent();
    assert.match(utcDate, /00[.:]00/);
    assert.match(await page.locator('#ovS').textContent(), /UTC/);

    await page.locator('#tz button[data-tz="local"]').click();
    await page.waitForFunction(() => document.querySelector('#tz button[data-tz="local"]')?.getAttribute('aria-pressed') === 'true');
    assert.match(await page.locator('#ovBody table.tbl thead').textContent(), /Tanggal \(lokal\)/);
    await page.locator('#tz button[data-tz="utc"]').click();

    const target = sample.signals.find((signal) => signal.decision.decision === 'SIGNAL_CANDIDATE');
    const button = page.locator(`tr[data-pick="${target.decision.signal_id}"] button.lnk`);
    await button.focus();
    await page.keyboard.press('Enter');
    await page.waitForFunction((signalId) => document.querySelector('#sigCard')?.dataset.signalId === signalId, target.decision.signal_id);
  } finally {
    await context.close();
  }
});

test('layout: no horizontal page overflow at 320, 390, 768, 1024, 1440', async () => {
  for (const width of [320, 390, 768, 1024, 1440]) {
    const {context, page} = await openPage(fulfillSample, {viewport: {width, height: 844}});
    try {
      await page.goto(`${baseUrl}/`, {waitUntil: 'domcontentloaded'});
      await page.waitForSelector('#ov[data-state="content"]');
      const metrics = await page.evaluate(() => {
        const ov = document.getElementById('ov');
        return {
          inner: window.innerWidth,
          doc: document.documentElement.scrollWidth,
          body: document.body.scrollWidth,
          ovScroll: ov.scrollWidth,
          ovClient: ov.clientWidth,
        };
      });
      assert.ok(metrics.doc <= metrics.inner, `document overflow at ${width}: ${JSON.stringify(metrics)}`);
      assert.ok(metrics.body <= metrics.inner, `body overflow at ${width}: ${JSON.stringify(metrics)}`);
      assert.ok(metrics.ovScroll <= metrics.ovClient, `overlay overflow at ${width}: ${JSON.stringify(metrics)}`);
    } finally {
      await context.close();
    }
  }
});
