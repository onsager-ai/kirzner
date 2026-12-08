import assert from 'node:assert/strict';
import { pathToFileURL } from 'node:url';
const [checkerPath, playwrightPath] = process.argv.slice(2);
const { chromium } = await import(playwrightPath.startsWith('/') ? pathToFileURL(playwrightPath).href : playwrightPath);
const { checkBlockInformation } = await import(pathToFileURL(checkerPath).href);
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  const states = [
    { id: 'empty', selector: '.empty', state: 'empty', maxHeight: 48, fullCard: '.card' },
    { id: 'ok', selector: '.ok', state: 'ok', maxHeight: 48 },
    { id: 'unavailable', selector: '.unavailable', state: 'unavailable', maxHeight: 48, reason: '.reason' },
  ];
  const metrics = [{ key: 'count/today', selector: '.count', required: true }];
  await page.setContent('<p class="empty">Nothing queued</p><p class="ok">All clear</p><p class="unavailable">Unavailable <span class="reason">Sync is paused</span></p><p class="count">3 today</p>');
  assert.deepEqual((await checkBlockInformation(page, { states, metrics })).findings, []);
  await page.setContent('<div class="empty card">Nothing queued</div><p class="ok" style="height:80px">All clear</p><p class="unavailable" style="height:80px">Unavailable <span class="reason" hidden>Sync is paused</span></p><p class="count">3 today</p><p class="count">Today: 3</p>');
  const codes = (await checkBlockInformation(page, { states, metrics })).findings.map(({ code }) => code);
  assert.deepEqual(codes, ['status-needs-compact-row', 'status-needs-compact-row', 'status-needs-compact-row', 'unavailable-needs-visible-reason', 'duplicate-metric']);
  await page.close();
} finally { await browser.close(); }
