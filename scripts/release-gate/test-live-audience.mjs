// Synthetic controls. The verifier navigates real fixture responses in Chromium.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { createServer } from 'node:https';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium } from '../../frontend/node_modules/playwright-core/index.mjs';
import { textDigest, verify } from './verify-audience.mjs';

const dir = await mkdtemp(join(tmpdir(), 'kirzner-audience-'));
let server;
let browser;
try {
  execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1', '-subj', '/CN=127.0.0.1',
    '-keyout', join(dir, 'key'), '-out', join(dir, 'cert')], { stdio: 'ignore' });
  const red = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAYAAAC56t6BAAAAEUlEQVR4nGP4z8DwH4QZMBgAoXkL9U3EmgcAAAAASUVORK5CYII=', 'base64');
  const blue = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAYAAAC56t6BAAAAEElEQVR4nGNgYPj/H4LRGQCVhQv15UfOvQAAAABJRU5ErkJggg==', 'base64');
  const key = await readFile(join(dir, 'key'));
  const cert = await readFile(join(dir, 'cert'));
  server = createServer({ key, cert }, (request, response) => {
    const { url } = request;
    if (url === '/redirect' || url === '/requires-login') {
      response.writeHead(302, { location: url === '/redirect' ? '/correct' : '/login' }).end();
    } else if (url === '/private' || url === '/missing.png') {
      response.writeHead(403).end();
    } else if (url.endsWith('.png')) {
      response.writeHead(200, { 'content-type': 'image/png' }).end(url === '/red.png' ? red : blue);
    } else {
      const text = url === '/stale' ? 'Previous edition' : 'Current edition';
      const asset = url === '/broken' ? 'missing' : url === '/wrong' ? 'blue' : 'red';
      response.writeHead(200, { 'content-type': 'text/html' }).end(`<main><h1>${text}</h1><img src="/${asset}.png" alt="Cover"></main>`);
    }
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
  const testBrowser = { newContext: options => browser.newContext({ ...options, ignoreHTTPSErrors: true }) };
  const origin = `https://127.0.0.1:${server.address().port}`;
  const copy = id => ({ id, kind: 'public-copy', url: `${origin}/${id}`,
    content: [{ selector: 'main h1', sha256: textDigest('Current edition') }], imageSelector: 'main img',
    images: [{ url: `${origin}/red.png`, width: 2, height: 3, alt: 'Cover' }] });
  const standalone = (id, url) => ({ id, kind: 'share-image', url: `${origin}/${url}.png`, images: [{ width: 2, height: 3,
    pixelsSha256: createHash('sha256').update(Buffer.from(Array(6).fill([255, 0, 0, 255]).flat())).digest('hex'),
  }] });
  const plan = { edition: 'test edition', revision: 'a'.repeat(40), outputs: [
    ...['correct', 'stale', 'broken', 'wrong', 'redirect', 'requires-login', 'private'].map(copy),
    { ...copy('pending'), url: undefined, kind: 'wechat' },
    standalone('export', 'red'), standalone('stale-export', 'blue'),
  ] };
  const observed = await verify(plan, testBrowser);
  assert.deepEqual(observed.map(({ status }) => status), [
    'verified', 'stale-content', 'image-load-failed', 'image-mismatch', 'redirected', 'login-required',
    'inaccessible', 'pending', 'verified', 'image-mismatch',
  ]);
  await assert.rejects(verify({ ...plan, outputs: [{ ...copy('copy'), kind: 'wechat' }] }, testBrowser), /platform post permalink/);
  await assert.rejects(verify({ ...plan, outputs: [{ ...copy('copy'), url: 'file:///tmp/approved.html' }] }, testBrowser), /HTTPS/);
  console.log('Audience browser synthetic controls passed');
} finally {
  await browser?.close();
  server?.close();
  await rm(dir, { recursive: true, force: true });
}
