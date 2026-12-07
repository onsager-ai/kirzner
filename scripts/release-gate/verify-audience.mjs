#!/usr/bin/env node
import { createHash } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';

const sha = /^[a-f0-9]{40}$/;
const digest = /^[a-f0-9]{64}$/;
const timeout = 20_000;
const postPaths = {
  wechat: ['mp.weixin.qq.com', /^\/(?:s|s\/[^/]+)$/],
  x: ['x.com', /^\/(?:[A-Za-z0-9_]+\/status|i\/article)\/\d+$/],
  bluesky: ['bsky.app', /^\/profile\/[^/]+\/post\/[^/]+$/],
};

export function textDigest(text) {
  return createHash('sha256').update(text.normalize('NFC').replace(/\s+/gu, ' ').trim()).digest('hex');
}

function requireValue(condition, message) {
  if (!condition) throw new Error(message);
}

function httpsUrl(value) {
  const url = new URL(value);
  requireValue(url.protocol === 'https:' && !url.username && !url.password, 'Expected a credential-free HTTPS URL');
  return url;
}

function validate(plan) {
  requireValue(typeof plan.edition === 'string' && plan.edition.trim() && sha.test(plan.revision), 'Expected edition and full source revision');
  requireValue(Array.isArray(plan.outputs) && plan.outputs.length, 'Expected at least one required audience output');
  const ids = new Set();
  for (const output of plan.outputs) {
    requireValue(/^[a-z][a-z0-9_-]*$/.test(output.id) && !ids.has(output.id), 'Expected unique output IDs');
    ids.add(output.id);
    requireValue(['release', 'public-copy', 'share-image', ...Object.keys(postPaths)].includes(output.kind), 'Unknown audience output kind');
    const url = output.url ? httpsUrl(output.url) : null;
    if (Object.hasOwn(postPaths, output.kind) && url) {
      const [host, path] = postPaths[output.kind];
      requireValue(url.host === host && path.test(url.pathname), 'Expected the platform post permalink');
      if (output.kind === 'wechat' && url.pathname === '/s') {
        requireValue(['__biz', 'mid', 'idx', 'sn'].every(key => url.searchParams.get(key)), 'Incomplete WeChat permalink');
      }
    }
    if (output.kind === 'release') {
      requireValue(sha.test(output.commit), 'Expected full product commit for release tag');
      requireValue(!url || (url.origin === 'https://github.com' && /^\/[\w.-]+\/[\w.-]+\/releases\/tag\/[^/]+$/.test(url.pathname) && !url.search && !url.hash), 'Expected a GitHub release permalink');
    }
    if (output.kind === 'public-copy' && url) {
      const platformHost = ['twitter.com', ...Object.values(postPaths).map(([host]) => host)]
        .some(host => url.hostname === host || url.hostname.endsWith(`.${host}`));
      requireValue(!platformHost, 'Use a platform post kind for social posts');
    }
    requireValue(Array.isArray(output.images), 'Declare the expected image inventory, using [] for text-only outputs');
    if (output.kind === 'share-image') {
      requireValue(output.images.length === 1 && digest.test(output.images[0]?.pixelsSha256), 'Expected one standalone image with a decoded pixel digest');
    } else {
      requireValue(Array.isArray(output.content) && output.content.length && output.content.every(({ selector, sha256 }) =>
        typeof selector === 'string' && selector && digest.test(sha256)), 'Expected content selectors and normalized text digests');
      requireValue(typeof output.imageSelector === 'string' && output.imageSelector, 'Expected a selector for the ordered image inventory');
    }
    for (const image of output.images) {
      requireValue(Number.isSafeInteger(image.width) && image.width > 0 && Number.isSafeInteger(image.height) && image.height > 0, 'Expected positive image dimensions');
      if (image.url !== undefined) httpsUrl(image.url);
      if (image.alt !== undefined) requireValue(typeof image.alt === 'string', 'Expected text alt');
      if (output.kind !== 'share-image') {
        requireValue(image.url || image.alt, 'Expected an image source or alt text that identifies the image');
      }
    }
  }
}

export function compareImages(expected, observed) {
  if (observed.length !== expected.length) return 'image-inventory-mismatch';
  for (const [index, image] of observed.entries()) {
    const target = expected[index];
    if (!image.loaded) return 'image-load-failed';
    if (image.width !== target.width || image.height !== target.height ||
        (target.pixelsSha256 && image.pixelsSha256 !== target.pixelsSha256) ||
        (target.url && image.url !== target.url) || (target.alt !== undefined && image.alt !== target.alt)) {
      return 'image-mismatch';
    }
  }
  return 'verified';
}

async function releaseStatus(url, commit) {
  const [, owner, repo, , , tag] = url.pathname.split('/');
  const api = `https://api.github.com/repos/${owner}/${repo}`;
  const options = {
    redirect: 'manual', signal: AbortSignal.timeout(timeout),
    headers: { accept: 'application/vnd.github+json', 'cache-control': 'no-cache' },
  };
  try {
    const release = await fetch(`${api}/releases/tags/${tag}`, options);
    if (release.status === 404) return 'pending';
    if (release.status >= 300 && release.status < 400) return 'redirected';
    if (!release.ok) return 'inaccessible';
    const published = await release.json();
    if (published.draft || !published.published_at || published.html_url !== url.href) return 'release-unobservable';
    const revision = await fetch(`${api}/commits/refs%2Ftags%2F${tag}`, options);
    if (revision.status >= 300 && revision.status < 400) return 'redirected';
    if (!revision.ok) return 'inaccessible';
    return (await revision.json()).sha === commit ? 'verified' : 'stale-revision';
  } catch {
    return 'inaccessible';
  }
}

async function readImages(locator, standalone = false) {
  return locator.evaluateAll(async (images, standalone) => Promise.all(images.map(async element => {
    if (!(element instanceof HTMLImageElement)) return { loaded: false };
    // WeChat often uses data-src until its own lazy loader comes into view.
    // Scroll / request normal lazy loading and decode the actual rendered source.
    element.loading = 'eager';
    element.scrollIntoView();
    const loaded = await Promise.race([
      element.decode().then(() => element.complete && element.naturalWidth > 0, () => false),
      new Promise(resolve => setTimeout(() => resolve(false), 8_000)),
    ]);
    const width = element.naturalWidth;
    const height = element.naturalHeight;
    let pixelsSha256;
    if (loaded && standalone && width * height <= 16_777_216) {
      const canvas = document.createElement('canvas');
      canvas.width = width;
      canvas.height = height;
      const context = canvas.getContext('2d');
      context.drawImage(element, 0, 0);
      const pixels = context.getImageData(0, 0, width, height).data;
      const hash = await crypto.subtle.digest('SHA-256', pixels);
      pixelsSha256 = Array.from(new Uint8Array(hash), byte => byte.toString(16).padStart(2, '0')).join('');
    }
    return { loaded, url: element.currentSrc, width, height, alt: element.alt, pixelsSha256 };
  })), standalone);
}

async function observe(browser, output) {
  if (!output.url) return { status: 'pending' };
  const result = { url: output.url };
  const context = await browser.newContext({ serviceWorkers: 'block' });
  try {
    const page = await context.newPage();
    page.setDefaultTimeout(timeout);
    const imageRequests = new Map();
    page.on('response', response => {
      if (response.request().resourceType() === 'image') imageRequests.set(response.url(), response.status());
    });
    const source = httpsUrl(output.url).href;
    let response;
    try {
      response = await page.goto(source, { waitUntil: 'domcontentloaded', timeout });
    } catch {
      return { ...result, status: 'inaccessible' };
    }
    const redirected = () => page.url() !== source || Boolean(response?.request().redirectedFrom());
    const login = () => /\/(?:login|signin|i\/flow\/login|wxverify|wapredirect)(?:[/?#]|$)/i.test(page.url());
    const loginForm = page.locator('input[type="password"], form[action*="login"], [data-testid="LoginForm_Login_Button"]');
    if (login()) return { ...result, status: 'login-required' };
    if (redirected()) return { ...result, status: 'redirected', observedUrl: page.url() };
    const httpStatus = response?.status();
    if (httpStatus === 404 && (output.kind === 'release' || Object.hasOwn(postPaths, output.kind))) {
      return { ...result, status: 'pending', httpStatus };
    }
    if (httpStatus !== 200) return { ...result, status: 'inaccessible', httpStatus };

    const contentSha256 = [];
    if (output.kind !== 'share-image') {
      for (const expected of output.content) {
        const content = page.locator(expected.selector);
        try {
          await content.waitFor({ state: 'visible' });
          contentSha256.push(textDigest(await content.innerText()));
        } catch {
          if (login() || await loginForm.first().isVisible()) return { ...result, status: 'login-required' };
          return { ...result, status: redirected() ? 'redirected' : 'content-unobservable' };
        }
        if (contentSha256.at(-1) !== expected.sha256) return { ...result, status: 'stale-content', contentSha256 };
      }
    }
    const standalone = output.kind === 'share-image';
    if (standalone && !response.headers()['content-type']?.startsWith('image/')) {
      return { ...result, status: 'image-load-failed' };
    }
    const images = await readImages(page.locator(standalone ? 'img' : output.imageSelector), standalone);
    if (login() || await loginForm.first().isVisible()) return { ...result, status: 'login-required' };
    if (redirected()) return { ...result, status: 'redirected', observedUrl: page.url() };
    for (const image of images) {
      const imageStatus = imageRequests.get(image.url);
      if (!standalone && imageStatus !== 200) image.loaded = false;
    }
    let status = compareImages(output.images, images);
    if (status === 'verified' && output.kind === 'release') status = await releaseStatus(new URL(source), output.commit);
    return { ...result, status, httpStatus, contentSha256, images };
  } catch {
    return { ...result, status: 'content-unobservable' };
  } finally {
    await context.close();
  }
}

export async function verify(plan, browser) {
  validate(plan);
  const outputs = [];
  for (const output of plan.outputs) {
    outputs.push({ id: output.id, kind: output.kind, expectedCommit: output.commit, ...await observe(browser, output) });
  }
  return outputs;
}

async function openBrowser() {
  const { chromium } = await import('../../frontend/node_modules/playwright-core/index.mjs');
  return chromium.launch({ executablePath: process.env.CHROMIUM_PATH });
}

async function main([planPath, receiptPath, ...extra]) {
  if (planPath === '--image-expectation' && receiptPath && !extra.length) {
    const browser = await openBrowser();
    try {
      const page = await browser.newPage();
      await page.goto(pathToFileURL(receiptPath).href, { timeout });
      const [image] = await readImages(page.locator('img'), true);
      requireValue(image?.pixelsSha256, 'Approved image could not be decoded');
      const { width, height, pixelsSha256 } = image;
      console.log(JSON.stringify({ width, height, pixelsSha256 }));
    } finally {
      await browser.close();
    }
    return;
  }
  requireValue(planPath && receiptPath && !extra.length, 'Expected private plan and new private receipt paths');
  const bytes = await readFile(planPath);
  const plan = JSON.parse(bytes);
  validate(plan);
  const browser = await openBrowser();
  try {
    const outputs = await verify(plan, browser);
    const verified = outputs.every(output => output.status === 'verified');
    await writeFile(receiptPath, JSON.stringify({
      edition: plan.edition, revision: plan.revision, observedAt: new Date().toISOString(),
      planSha256: createHash('sha256').update(bytes).digest('hex'),
      verifierSha256: createHash('sha256').update(await readFile(new URL(import.meta.url))).digest('hex'),
      verdict: verified ? 'verified' : 'incomplete', outputs,
    }, null, 2) + '\n', { flag: 'wx', mode: 0o600 });
    process.exitCode = verified ? 0 : 1;
  } finally {
    await browser.close();
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main(process.argv.slice(2)).catch(() => {
    console.error('Audience verification could not run or write its private receipt. Check the plan, Chromium installation and receipt path.');
    process.exitCode = 2;
  });
}
