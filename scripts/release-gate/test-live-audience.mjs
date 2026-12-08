// Synthetic controls. The operator CLI navigates real fixture responses in Chromium.
import assert from 'node:assert/strict';
import { execFile, execFileSync } from 'node:child_process';
import { createHash, X509Certificate } from 'node:crypto';
import { mkdtemp, readFile, rm, stat, symlink, writeFile, chmod } from 'node:fs/promises';
import { createServer } from 'node:https';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { chromium } from '../../frontend/node_modules/playwright-core/index.mjs';
import { observeContent, textDigest } from './verify-audience.mjs';

const dir = await mkdtemp(join(tmpdir(), 'kirzner-audience-'));
const root = fileURLToPath(new URL('../../', import.meta.url));
const entrypoint = 'scripts/release-gate/verify-audience.mjs';
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
let server;
try {
  const rendererBrowser = await chromium.launch();
  try {
    const page = await rendererBrowser.newPage();
    await page.setContent('<div id="hidden">Visible <span style="display:none">secret</span><div><span aria-label="Post 1 of 4" style="display:block">1/4</span></div></div>' +
      '<div id="trailing">Approved body<div><span aria-label="Post 1 of 4" style="display:block">1/4</span></div></div>' +
      '<div id="embedded"><p>Body <span aria-label="Post 1 of 4">1/4</span> continues</p></div>' +
      '<div id="embedded-end"><p>Body <span aria-label="Post 1 of 4">1/4</span></p></div>' +
      '<div id="trailing-space">Approved body<div><span aria-label="Post 1 of 4" style="display:block">1/4</span></div> </div>' +
      '<div id="hidden-badge">Body <span aria-label="Post 1 of 4" style="display:none">1/4</span><br>1/4</div>' +
      '<div id="hidden-link">https://example.com/abc <a href="https://example.com/abc" style="display:none">https://example.com/a...</a></div>' +
      '<div id="exact-link">https://example.com/abc <a href="https://example.com/abc">https://example.com/a...</a></div>' +
      '<div id="spoof"><a href="https://example.com.evil/abc">example.com/a...</a></div>' +
      '<div id="opacity" style="opacity:0">Still visible to Playwright</div>' +
      '<div id="scheme">Link <a href="https://example.com/abc">http://example.com/a...</a></div>' +
      '<div id="wrong">Link <a href="https://example.com/other">https://example.com/a...</a></div>' +
      '<div id="valid">Link <a href="https://example.com/abc">example.com/a...</a></div>' +
      '<div id="scheme-stripped">Link <a href="https://Example.com/Case?x=1#part">EXAMPLE.com/Case?x=1#part</a></div>' +
      '<div id="scheme-stripped-origin">Link <a href="https://agent-landscape.vercel.app/">agent-landscape.vercel.app</a></div>' +
      '<div id="scheme-stripped-pathless-suffix"><a href="https://example.com/?x=1">example.com?x=1</a></div>' +
      '<div id="scheme-stripped-wrong-host"><a href="https://example.com/Case">other.com/Case</a></div>' +
      '<div id="scheme-stripped-wrong-path"><a href="https://example.com/Case">example.com/case</a></div>' +
      '<div id="scheme-stripped-wrong-suffix"><a href="https://example.com/Case?x=1#part">example.com/Case?x=2#part</a></div>' +
      '<div id="scheme-stripped-port-scheme"><a href="http://example.com/a">example.com:443/a</a></div>' +
      '<div id="scheme-stripped-empty-userinfo-ellipsis"><a href="https://@example.com/abc">example.com/a...</a></div>' +
      '<div id="scheme-stripped-empty-fragment"><a href="https://example.com/a">example.com/a#</a></div>' +
      '<div id="scheme-stripped-user-label"><a href="https://example.com/a">user@example.com/a</a></div>' +
      '<div id="scheme-stripped-empty-user-label"><a href="https://example.com">@example.com</a></div>' +
      '<div id="scheme-stripped-user-href"><a href="https://user@example.com/a">example.com/a</a></div>' +
      '<div id="scheme-stripped-empty-user-href"><a href="https://@example.com">example.com</a></div>' +
      '<div id="scheme-stripped-trailing-slash"><a href="https://example.com/a/">example.com/a</a></div>' +
      '<div id="scheme-stripped-dot-segment"><a href="https://example.com/a">example.com/x/../a</a></div>' +
      '<div id="scheme-stripped-empty-query"><a href="https://example.com/a">example.com/a?</a></div>' +
      '<div id="scheme-stripped-fragment"><a href="https://example.com/a#c">example.com/a#b</a></div>' +
      '<div id="scheme-stripped-label"><a href="https://example.com/read">Read more</a></div>' +
      '<div id="plain-link">github.com/onsager-ai/k... <a href="https://github.com/onsager-ai/kirzner/releases/tag/kirzner-v0.1.0">github.com/onsager-ai/k...</a></div>' +
      '<div id="block-link">Read <a style="display:block" href="https://example.com/abc">example.com/a...</a></div>' +
      '<div id="contents"><span style="display:contents"><span>Visible child <a href="https://example.com/contents">example.com/con...</a></span></span></div>' +
      '<div id="inline-flex-badge">Body<div style="display:inline-flex"><span aria-label="Post 1 of 4">1/4</span></div></div>' +
      '<div id="empty-between-block-link">Before <a style="display:block" href="https://example.com/abc">example.com/a...</a><span style="display:none"></span>Next</div>' +
      '<div id="empty-inline-anchor"><a href="https://example.com/abc">example.com/a...</a><div style="height:1px"></div>Next</div>' +
      '<div id="absolute-empty-inline-anchor"><a href="https://example.com/abc">example.com/a...</a><div style="position:absolute;width:1px;height:1px"></div> Next</div>' +
      '<div id="flex-floated-empty-inline-anchor"><div style="display:flex"><a href="https://example.com/abc">example.com/a...</a><div style="float:left;height:1px"></div>Next</div></div>' +
      '<div id="block-floated-empty-inline-anchor"><a href="https://example.com/abc">example.com/a...</a><div style="float:left;height:1px"></div>Next</div>' +
      '<div id="hidden-empty-inline-anchor"><a href="https://example.com/abc">example.com/a...</a><div style="display:none"></div>Next</div>');
    const rendered = async id => (await page.locator(`#${id}`).evaluateAll(observeContent, 'bluesky')).text;
    assert.equal(await rendered('hidden'), 'Visible');
    assert.equal(await rendered('trailing'), 'Approved body');
    assert.equal(await rendered('trailing-space'), 'Approved body');
    assert.equal(await rendered('hidden-badge'), 'Body\n1/4');
    assert.equal(await rendered('hidden-link'), 'https://example.com/abc');
    assert.equal(await rendered('exact-link'), 'https://example.com/abc https://example.com/abc');
    assert.equal(await rendered('spoof'), 'example.com/a...');
    assert.equal(await rendered('opacity'), 'Still visible to Playwright');
    assert.equal(await rendered('embedded'), 'Body 1/4 continues');
    assert.equal(await rendered('embedded-end'), 'Body 1/4');
    assert.equal(await rendered('scheme'), 'Link http://example.com/a...');
    assert.equal(await rendered('wrong'), 'Link https://example.com/a...');
    assert.equal(await rendered('valid'), 'Link https://example.com/abc');
    assert.equal(await rendered('scheme-stripped'), 'Link https://EXAMPLE.com/Case?x=1#part');
    assert.equal(await rendered('scheme-stripped-origin'), 'Link https://agent-landscape.vercel.app');
    assert.equal(await rendered('scheme-stripped-pathless-suffix'), 'example.com?x=1');
    assert.equal(await rendered('scheme-stripped-wrong-host'), 'other.com/Case');
    assert.equal(await rendered('scheme-stripped-wrong-path'), 'example.com/case');
    assert.equal(await rendered('scheme-stripped-wrong-suffix'), 'example.com/Case?x=2#part');
    for (const id of ['scheme-stripped-port-scheme', 'scheme-stripped-empty-fragment', 'scheme-stripped-user-label',
      'scheme-stripped-empty-user-label', 'scheme-stripped-user-href', 'scheme-stripped-empty-user-href',
      'scheme-stripped-trailing-slash', 'scheme-stripped-dot-segment', 'scheme-stripped-empty-query', 'scheme-stripped-fragment']) {
      assert.match(await rendered(id), /example\.com/u, `${id} must not expand`);
      assert.doesNotMatch(await rendered(id), /https:\/\//u, `${id} must retain its visible label`);
    }
    assert.doesNotMatch(await rendered('scheme-stripped-port-scheme'), /https:\/\/example\.com:443\/a/u);
    assert.doesNotMatch(await rendered('scheme-stripped-port-scheme'), /http:\/\/example\.com:443\/a/u);
    assert.doesNotMatch(await rendered('scheme-stripped-port-scheme'), /http:\/\/example\.com\/a/u);
    assert.match(await rendered('scheme-stripped-port-scheme'), /example\.com:443\/a/u);
    assert.equal(await rendered('scheme-stripped-empty-userinfo-ellipsis'), 'example.com/a...');
    assert.equal(await rendered('scheme-stripped-label'), 'Read more');
    assert.equal(await rendered('plain-link'), 'github.com/onsager-ai/k... https://github.com/onsager-ai/kirzner/releases/tag/kirzner-v0.1.0');
    assert.equal(await rendered('block-link'), 'Read\nhttps://example.com/abc');
    assert.equal(await rendered('contents'), 'Visible child https://example.com/contents');
    assert.equal(await rendered('inline-flex-badge'), 'Body');
    assert.equal(await rendered('empty-between-block-link'), 'Before\nhttps://example.com/abc\nNext');
    assert.equal(await rendered('empty-inline-anchor'), 'https://example.com/abc\nNext');
    assert.equal(await rendered('absolute-empty-inline-anchor'), 'https://example.com/abc Next');
    assert.equal(await rendered('flex-floated-empty-inline-anchor'), 'https://example.com/abc\nNext');
    assert.equal(await rendered('block-floated-empty-inline-anchor'), 'https://example.com/abcNext');
    assert.equal(await rendered('hidden-empty-inline-anchor'), 'https://example.com/abcNext');
  } finally {
    await rendererBrowser.close();
  }

  execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1', '-subj', '/CN=127.0.0.1',
    '-keyout', join(dir, 'key'), '-out', join(dir, 'cert')], { stdio: 'ignore' });
  const red = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAYAAAC56t6BAAAAEUlEQVR4nGP4z8DwH4QZMBgAoXkL9U3EmgcAAAAASUVORK5CYII=', 'base64');
  const blue = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAYAAAC56t6BAAAAEElEQVR4nGNgYPj/H4LRGQCVhQv15UfOvQAAAABJRU5ErkJggg==', 'base64');
  const key = await readFile(join(dir, 'key'));
  const cert = await readFile(join(dir, 'cert'));
  const publicKey = new X509Certificate(cert).publicKey.export({ format: 'der', type: 'spki' });
  const certPin = createHash('sha256').update(publicKey).digest('base64');
  const wrapper = join(dir, 'chromium');
  await writeFile(wrapper, '#!/bin/sh\nexec "$KIRZNER_TEST_CHROMIUM" --ignore-certificate-errors-spki-list=' +
    certPin + ' "$@"\n', { mode: 0o700 });

  server = createServer({ key, cert }, (request, response) => {
    const { url } = request;
    const redirects = { '/redirect': '/correct', '/requires-login': '/login', '/image-redirect': '/red.png' };
    if (Object.hasOwn(redirects, url)) {
      response.writeHead(302, { location: redirects[url] }).end();
    } else if (url === '/private' || url === '/missing.png') {
      response.writeHead(403).end();
    } else if (url.endsWith('.png')) {
      response.writeHead(200, { 'content-type': 'image/png' }).end(url === '/red.png' ? red : blue);
    } else {
      const text = url === '/stale' ? 'Previous edition' : 'Current edition';
      const assets = {
        '/broken': '/missing.png', '/wrong': '/blue.png', '/redirected-image': '/image-redirect#cover',
        '/same-url-stale': '/edition.png',
      };
      const image = '<img src="' + (assets[url] ?? '/red.png') + '" alt="Cover">';
      const lazy = '<img src="/blue.png" data-src="/red.png#first" alt="Cover">' +
        '<div style="height:1500px"></div><img src="/blue.png" data-src="/image-redirect#second" alt="Cover">' +
        '<script>const observer = new IntersectionObserver(entries => {' +
        'for (const {target, isIntersecting} of entries) if (isIntersecting) ' +
        'setTimeout(() => { if (target.getBoundingClientRect().top < innerHeight && ' +
        'target.getBoundingClientRect().bottom > 0) target.src = target.dataset.src; }, 150);' +
        '}); document.querySelectorAll("img").forEach(img => observer.observe(img));</script>';
      const heading = (url === '/hidden-first' ? '<h1 style="display:none">Other text</h1>' : '') +
        '<h1>' + text + '</h1>' + (url === '/ambiguous' ? '<h1>Other text</h1>' : '');
      response.writeHead(200, { 'content-type': 'text/html' }).end(
        '<title>' + text + '</title><main>' + heading + (url === '/lazy' ? lazy : image) + '</main>');
    }
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const origin = 'https://127.0.0.1:' + server.address().port;
  const node = promisify(execFile);
  const run = async (args, expectedExit = 0, cwd = root, script = entrypoint) => {
    const env = { ...process.env, CHROMIUM_PATH: wrapper,
      KIRZNER_TEST_CHROMIUM: process.env.CHROMIUM_PATH ?? chromium.executablePath() };
    try {
      const { stdout } = await node(process.execPath, [script, ...args], { cwd, env });
      assert.equal(expectedExit, 0, 'Expected CLI to fail');
      return stdout.trim();
    } catch (error) {
      assert.equal(error.code, expectedExit, error.stderr || error.message);
      return error.stdout.trim();
    }
  };
  const copy = id => ({ id, kind: 'public-copy', url: origin + '/' + id,
    content: [{ selector: 'main h1', sha256: textDigest('Current edition') }], imageSelector: 'main img',
    images: [{ url: origin + '/red.png', width: 2, height: 3, alt: 'Cover' }] });
  const redDigest = hash(Buffer.from(Array(6).fill([255, 0, 0, 255]).flat()));
  const standalone = (id, url) => ({ id, kind: 'share-image', url: origin + '/' + url + '.png',
    images: [{ width: 2, height: 3, pixelsSha256: redDigest }] });
  const plan = { edition: 'test edition', revision: 'a'.repeat(40), outputs: [
    ...['correct', 'stale', 'broken', 'wrong', 'redirect', 'requires-login', 'private', 'ambiguous', 'redirected-image', 'hidden-first'].map(copy),
    { ...copy('pending'), url: undefined, kind: 'wechat' },
    { ...copy('lazy'), images: [
      { ...copy('lazy').images[0], url: origin + '/red.png#first' },
      { ...copy('lazy').images[0], url: origin + '/image-redirect#second' },
    ] },
    standalone('export', 'red'), standalone('stale-export', 'blue'),
    // The blue fixture at the expected URL still satisfies inline identity and dimensions.
    { ...copy('same-url-stale'), images: [{ ...copy('same-url-stale').images[0], url: origin + '/edition.png' }] },
    { ...copy('hidden-title'), content: [{ selector: 'head title', sha256: textDigest('Current edition') }] },
  ] };
  const planPath = join(dir, 'plan');
  const receipt = join(dir, 'receipt');
  const writePlan = outputs => writeFile(planPath, JSON.stringify({ ...plan, outputs }));
  await writePlan(plan.outputs);
  await run([planPath, receipt], 2);
  await assert.rejects(stat(receipt), { code: 'ENOENT' });
  assert.equal(await run(['--allow-loopback', planPath, receipt], 1), '');
  const incomplete = JSON.parse(await readFile(receipt, 'utf8'));
  assert.deepEqual(incomplete.outputs.map(({ status }) => status), [
    'verified', 'stale-content', 'image-load-failed', 'image-mismatch', 'redirected', 'login-required',
    'inaccessible', 'content-unobservable', 'verified', 'verified', 'pending', 'verified', 'verified', 'image-mismatch', 'verified',
    'content-unobservable',
  ]);
  assert.equal(incomplete.outputs[7].selectorIndex, 0);
  assert.equal(incomplete.outputs[7].visibleMatches, 2);
  assert.equal(incomplete.outputs[11].images[1].responseUrl, origin + '/red.png');
  assert.equal(incomplete.outputs.at(-1).selectorIndex, 0);
  assert.equal(incomplete.outputs.at(-1).reason, 'selector-did-not-resolve-to-visible-content');

  const approved = join(dir, 'approved image.png');
  await writeFile(approved, red);
  assert.deepEqual(JSON.parse(await run(['--image-expectation', approved])), { width: 2, height: 3, pixelsSha256: redDigest });
  const icon = await run(['--image-expectation', 'frontend/public/icon-192.png']);
  assert.deepEqual([JSON.parse(icon).width, JSON.parse(icon).height], [192, 192]);

  const link = join(dir, 'checkout');
  await symlink(root, link);
  const verifiedReceipt = join(dir, 'verified');
  await writePlan([copy('correct'), standalone('export', 'red')]);
  const token = await run(['--allow-loopback', planPath, verifiedReceipt], 0, link, join(link, entrypoint));
  const verifiedBytes = await readFile(verifiedReceipt);
  const verified = JSON.parse(verifiedBytes);
  assert.equal(verified.scope, 'listed-outputs');
  assert.equal(verified.verdict, 'verified');
  assert.equal(token, hash(verifiedBytes));
  assert.equal((await stat(verifiedReceipt)).mode & 0o777, 0o600);
  const check = (path, hash, exit = 0) => run(['--allow-loopback', '--check-receipt', planPath, path, hash], exit);
  assert.equal(await check(verifiedReceipt, token), 'verified-listed-outputs');
  await check(join(dir, 'missing'), token, 2);
  await check(verifiedReceipt, '0'.repeat(64), 2);
  await chmod(verifiedReceipt, 0o644);
  await check(verifiedReceipt, token, 2);
  await chmod(verifiedReceipt, 0o600);
  const symlinkReceipt = join(dir, 'symlink-receipt');
  await symlink(verifiedReceipt, symlinkReceipt);
  await check(symlinkReceipt, token, 2);
  await run(['--allow-loopback', planPath, symlinkReceipt], 2);
  assert.equal(await run(['--allow-loopback', planPath, verifiedReceipt], 2), '');
  assert.deepEqual(await readFile(verifiedReceipt), verifiedBytes);

  await writePlan([copy('correct')]);
  await check(verifiedReceipt, token, 2);
  const rerunReceipt = join(dir, 'rerun');
  const secondToken = await run(['--allow-loopback', planPath, rerunReceipt]);
  const thirdReceipt = join(dir, 'third');
  const thirdToken = await run(['--allow-loopback', planPath, thirdReceipt]);
  assert.notEqual(secondToken, thirdToken);
  await check(rerunReceipt, thirdToken, 2);
  await writePlan([]);
  await run(['--allow-loopback', planPath, join(dir, 'empty')], 2);
  await check(rerunReceipt, secondToken, 2);
  await assert.rejects(stat(join(dir, 'empty')), { code: 'ENOENT' });

  console.log('Audience browser and CLI synthetic controls passed');
} finally {
  server?.close();
  await rm(dir, { recursive: true, force: true });
}
