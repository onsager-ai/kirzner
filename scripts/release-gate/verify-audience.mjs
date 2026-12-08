#!/usr/bin/env node
import { createHash, randomUUID } from 'node:crypto';
import { constants, existsSync, realpathSync } from 'node:fs';
import { open, readFile, writeFile } from 'node:fs/promises';
import { isIP } from 'node:net';
import { fileURLToPath, pathToFileURL } from 'node:url';

const sha = /^[a-f0-9]{40}$/;
const digest = /^[a-f0-9]{64}$/;
const timeout = 20_000;
const scope = 'listed-outputs';
const postPaths = {
  wechat: ['mp.weixin.qq.com', /^\/(?:s|s\/[^/]+)$/],
  x: ['x.com', /^\/(?:[A-Za-z0-9_]+\/status|i\/article)\/\d+$/],
  bluesky: ['bsky.app', /^\/profile\/[^/]+\/post\/[^/]+$/],
};

export function textDigest(text) {
  return sha256(text.normalize('NFC').replace(/\s+/gu, ' ').trim());
}

export function observeContent(elements, kind) {
  const visible = elements;
  if (visible.length !== 1) return { visibleMatches: visible.length, text: null };
  const element = visible[0];
  if (kind !== 'bluesky') return { visibleMatches: 1, text: element.innerText };

  const isElementVisible = el => {
    const style = getComputedStyle(el);
    return style.display !== 'none' && style.visibility !== 'hidden' && style.visibility !== 'collapse' &&
      (style.display === 'contents' || el.getClientRects().length > 0);
  };
  const hasHiddenAncestor = node => {
    for (let parent = node; parent && parent !== element; parent = parent.parentElement) {
      if (!isElementVisible(parent)) return true;
    }
    return false;
  };
  let badge = null;
  const blockDisplays = new Set(['block', 'flex', 'grid', 'list-item', 'table', 'table-row', 'flow-root']);
  for (const candidate of element.querySelectorAll('span[aria-label]')) {
    const match = /^Post (\d+) of (\d+)$/.exec(candidate.getAttribute('aria-label'));
    if (!match || !isElementVisible(candidate) || hasHiddenAncestor(candidate) ||
        candidate.innerText.trim() !== `${match[1]}/${match[2]}`) continue;
    const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    let trailing = false;
    while (walker.nextNode()) {
      const textNode = walker.currentNode;
      if (candidate.contains(textNode) || !(candidate.compareDocumentPosition(textNode) & Node.DOCUMENT_POSITION_FOLLOWING)) continue;
      const parent = textNode.parentElement;
      if (!parent || hasHiddenAncestor(parent) || !isElementVisible(parent)) continue;
      const range = document.createRange();
      range.selectNodeContents(textNode);
      if (range.getClientRects().length && textNode.nodeValue.trim()) { trailing = true; break; }
    }
    let badgeBlock = candidate.parentElement;
    if (badgeBlock && badgeBlock !== element && badgeBlock.innerText.trim() !== candidate.innerText.trim()) {
      while (badgeBlock && badgeBlock !== element && !blockDisplays.has(getComputedStyle(badgeBlock).display)) {
        badgeBlock = badgeBlock.parentElement;
      }
    }
    if (!trailing && badgeBlock && badgeBlock !== element && badgeBlock.innerText.trim() === candidate.innerText.trim()) {
      badge = candidate;
      break;
    }
  }

  const expandedLinks = new Map();
  for (const anchor of element.querySelectorAll('a[href]')) {
    if (!isElementVisible(anchor) || hasHiddenAncestor(anchor)) continue;
    const label = anchor.innerText.trim();
    const ellipsized = /(?:\.\.\.|…)$/u.test(label);
    try {
      const rawHref = anchor.getAttribute('href');
      const url = new URL(rawHref, anchor.baseURI);
      if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password) continue;
      const hrefMatch = /^(https?:\/\/)([^/?#]*)([\s\S]*)$/iu.exec(rawHref);
      const visibleLabel = label.trim();
      const labelDelimiter = visibleLabel.search(/[/?#]/u);
      const hrefAuthority = hrefMatch?.[2];
      const labelAuthority = labelDelimiter < 0 ? visibleLabel : visibleLabel.slice(0, labelDelimiter);
      if (hrefAuthority?.includes('@') || labelAuthority.includes('@')) continue;
      if (!ellipsized) {
        if (!hrefMatch || /\s/u.test(rawHref) || rawHref !== rawHref.trim() ||
            /\s|:\/\//u.test(visibleLabel) ||
            !hrefAuthority) continue;
        const hrefTail = hrefMatch[3];
        const labelTail = labelDelimiter < 0 ? '' : visibleLabel.slice(labelDelimiter);
        let displayUrl;
        try { displayUrl = new URL(`${url.protocol}//${visibleLabel}`); } catch { continue; }
        const bareOrigin = labelTail === '' && (hrefTail === '' || hrefTail === '/');
        if (displayUrl.protocol !== url.protocol || displayUrl.username || displayUrl.password ||
            displayUrl.hostname !== url.hostname || displayUrl.port !== url.port ||
            hrefAuthority.toLowerCase() !== labelAuthority.toLowerCase() ||
            (!bareOrigin && labelTail !== hrefTail)) continue;
        expandedLinks.set(anchor, `${url.protocol}//${label}`);
        continue;
      }
      const visiblePrefix = label.endsWith('...') ? label.slice(0, -3) : label.slice(0, -1);
      if (!visiblePrefix) continue;
      const scheme = /^(https?):\/\//iu.exec(visiblePrefix)?.[1]?.toLowerCase();
      if (scheme && url.protocol !== `${scheme}:`) continue;
      const rest = scheme ? visiblePrefix.slice(visiblePrefix.indexOf('://') + 3) : visiblePrefix;
      const delimiter = rest.search(/[/?#]/u);
      const hostPrefix = delimiter < 0 ? rest : rest.slice(0, delimiter);
      const visiblePath = delimiter < 0 ? '' : rest.slice(delimiter);
      if (!hostPrefix) continue;
      if (delimiter < 0) {
        if (!url.host.toLowerCase().startsWith(hostPrefix.toLowerCase())) continue;
      } else {
        if (url.host.toLowerCase() !== hostPrefix.toLowerCase()) continue;
        const pathAndSuffix = `${url.pathname}${url.search}${url.hash}`;
        if (!pathAndSuffix.startsWith(visiblePath)) continue;
      }
      expandedLinks.set(anchor, url.href);
    } catch {
      // Keep invalid destinations' visible labels.
    }
  }
  if (!badge && expandedLinks.size === 0) return { visibleMatches: 1, text: element.innerText };

  const containsReplacement = node => node === badge || expandedLinks.has(node) ||
    [...(node.childNodes ?? [])].some(containsReplacement);
  const extract = node => {
    if (node === badge) return '';
    if (expandedLinks.has(node)) return expandedLinks.get(node);
    if (node.nodeType === Node.TEXT_NODE) {
      const range = document.createRange();
      range.selectNodeContents(node);
      return range.getClientRects().length ? node.nodeValue : '';
    }
    if (node.nodeType !== Node.ELEMENT_NODE || !isElementVisible(node)) return '';
    if (node.tagName === 'BR') return '\n';
    if (!containsReplacement(node)) return node.innerText;
    const children = [...node.childNodes];
    let text = '';
    let prevWasBlock = false;
    for (const child of children) {
      const piece = extract(child);
      const isBlock = child.nodeType === Node.ELEMENT_NODE && blockDisplays.has(getComputedStyle(child).display);
      if (!piece) {
        const style = child.nodeType === Node.ELEMENT_NODE ? getComputedStyle(child) : null;
        const parentDisplay = child.parentElement ? getComputedStyle(child.parentElement).display : '';
        const inFlow = style?.position !== 'absolute' && style?.position !== 'fixed' &&
          (style?.cssFloat === 'none' || ['flex', 'inline-flex', 'grid', 'inline-grid'].includes(parentDisplay));
        if (child.nodeType === Node.ELEMENT_NODE && isBlock && isElementVisible(child) && child !== badge && inFlow) {
          prevWasBlock = true;
        }
        continue;
      }
      if (text && (isBlock || prevWasBlock)) {
        text = text.trimEnd();
        if (text && !text.endsWith('\n')) text += '\n';
      }
      text += piece;
      prevWasBlock = isBlock;
    }
    return text;
  };
  let text = extract(element).trim();
  while (text.endsWith('\n')) text = text.slice(0, -1);
  return { visibleMatches: 1, text };
}

const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');

function requireValue(condition, message) {
  if (!condition) throw new Error(message);
}

function httpsUrl(value, allowLoopback) {
  const url = new URL(value);
  requireValue(url.protocol === 'https:' && !url.username && !url.password, 'Expected a credential-free HTTPS URL');
  const host = url.hostname.replace(/\.$/, '');
  if (allowLoopback && host === '127.0.0.1') return url;
  requireValue(!isIP(host.replace(/^\[|\]$/g, '')) && host.includes('.') &&
    !/\.(?:localhost|local|test|invalid|internal)$/.test(host), 'Expected a public audience hostname');
  return url;
}

function validate(plan, allowLoopback) {
  requireValue(typeof plan.edition === 'string' && plan.edition.trim() && sha.test(plan.revision), 'Expected edition and full source revision');
  requireValue(Array.isArray(plan.outputs) && plan.outputs.length, 'Expected at least one required audience output');
  const ids = new Set();
  for (const output of plan.outputs) {
    requireValue(/^[a-z][a-z0-9_-]*$/.test(output.id) && !ids.has(output.id), 'Expected unique output IDs');
    ids.add(output.id);
    requireValue(['release', 'public-copy', 'share-image', ...Object.keys(postPaths)].includes(output.kind), 'Unknown audience output kind');
    const url = output.url ? httpsUrl(output.url, allowLoopback) : null;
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
      if (image.url !== undefined) httpsUrl(image.url, allowLoopback);
      if (image.alt !== undefined) requireValue(typeof image.alt === 'string', 'Expected text alt');
      if (output.kind !== 'share-image') {
        requireValue(image.url || image.alt, 'Expected an image source or alt text that identifies the image');
        requireValue(image.pixelsSha256 === undefined, 'Decoded pixel digests are supported for standalone images');
      }
    }
  }
}

export function compareImages(expected, observed) {
  if (observed.length !== expected.length) return 'image-inventory-mismatch';
  for (const [index, image] of observed.entries()) {
    const target = expected[index];
    if (!image.loaded) return 'image-load-failed';
    const source = target.url && new URL(target.url).href;
    if (image.width !== target.width || image.height !== target.height ||
        (target.pixelsSha256 && image.pixelsSha256 !== target.pixelsSha256) ||
        (source && source !== image.url && source !== image.responseUrl) ||
        (target.alt !== undefined && image.alt !== target.alt)) {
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
  return locator.evaluateAll(async (images, standalone) => {
    const results = [];
    for (const element of images) {
      if (!(element instanceof HTMLImageElement)) {
        results.push({ loaded: false });
        continue;
      }
      const initialSource = element.currentSrc;
      const lazySource = element.dataset.src && new URL(element.dataset.src, element.baseURI).href;
      const sourceReady = () => element.currentSrc && (!lazySource ||
        element.currentSrc === lazySource || (element.currentSrc !== initialSource &&
          (element.src === lazySource || !element.hasAttribute('data-src'))));
      // Keep each image in view while the site's own lazy loader sets its source.
      element.loading = 'eager';
      element.scrollIntoView({ behavior: 'instant' });
      const deadline = performance.now() + 8_000;
      while (!sourceReady() && performance.now() < deadline) {
        await new Promise(resolve => setTimeout(resolve, 50));
      }
      const url = element.currentSrc;
      let timer;
      const loaded = Boolean(sourceReady() &&
        await Promise.race([
          element.decode().then(() => element.complete && element.currentSrc === url &&
            element.naturalWidth > 0 && element.naturalHeight > 0 && element.checkVisibility(), () => false),
          new Promise(resolve => { timer = setTimeout(() => resolve(false), Math.max(0, deadline - performance.now())); }),
        ]).finally(() => clearTimeout(timer)));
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
      results.push({ loaded, url, width, height, alt: element.alt, pixelsSha256 });
    }
    return results;
  }, standalone);
}

function networkUrl(source) {
  const url = new URL(source);
  url.hash = '';
  return url.href;
}

async function observe(browser, output) {
  if (!output.url) return { status: 'pending' };
  const result = { url: output.url };
  const context = await browser.newContext({ serviceWorkers: 'block' });
  try {
    const page = await context.newPage();
    page.setDefaultTimeout(timeout);
    const imageResponses = new Map();
    page.on('response', response => {
      if (response.request().resourceType() !== 'image' || !response.ok() ||
          !['http:', 'https:'].includes(new URL(response.url()).protocol)) return;
      for (let request = response.request(); request; request = request.redirectedFrom()) {
        imageResponses.set(networkUrl(request.url()), response.url());
      }
    });
    const source = new URL(output.url).href;
    let response;
    try {
      response = await page.goto(source, { waitUntil: 'domcontentloaded', timeout });
    } catch {
      return { ...result, status: 'inaccessible' };
    }
    const redirected = () => page.url() !== source || Boolean(response?.request().redirectedFrom());
    const login = () => /\/(?:login|signin|i\/flow\/login|wxverify|wapredirect)(?:[/?#]|$)/i.test(page.url());
    const challenge = () => output.kind === 'wechat' && /\/wappoc_appmsgcaptcha(?:[/?#]|$)/i.test(page.url());
    const loginForm = page.locator('input[type="password"], form[action*="login"], [data-testid="LoginForm_Login_Button"]');
    if (challenge()) return { ...result, status: 'challenge-required' };
    if (login()) return { ...result, status: 'login-required' };
    if (redirected()) return { ...result, status: 'redirected', observedUrl: page.url() };
    const httpStatus = response?.status();
    if (httpStatus === 404 && (output.kind === 'release' || Object.hasOwn(postPaths, output.kind))) {
      return { ...result, status: 'pending', httpStatus };
    }
    if (httpStatus !== 200) return { ...result, status: 'inaccessible', httpStatus };

    const contentSha256 = [];
    if (output.kind !== 'share-image') {
      for (const [selectorIndex, expected] of output.content.entries()) {
        const content = page.locator(expected.selector).filter({ visible: true });
        try {
          await content.first().waitFor({ state: 'visible' });
          const observation = await content.evaluateAll(observeContent, output.kind);
          if (observation.visibleMatches !== 1) {
            return { ...result, status: 'content-unobservable', selectorIndex, visibleMatches: observation.visibleMatches };
          }
          contentSha256.push(textDigest(observation.text));
        } catch {
          if (challenge()) return { ...result, status: 'challenge-required' };
          if (login() || await loginForm.first().isVisible()) return { ...result, status: 'login-required' };
          return { ...result, status: redirected() ? 'redirected' : 'content-unobservable', selectorIndex,
            reason: 'selector-did-not-resolve-to-visible-content' };
        }
        if (contentSha256.at(-1) !== expected.sha256) return { ...result, status: 'stale-content', selectorIndex, contentSha256 };
      }
    }
    const standalone = output.kind === 'share-image';
    if (standalone && !response.headers()['content-type']?.startsWith('image/')) {
      return { ...result, status: 'image-load-failed' };
    }
    const images = await readImages(page.locator(standalone ? 'img' : output.imageSelector), standalone);
    if (challenge()) return { ...result, status: 'challenge-required' };
    if (login() || await loginForm.first().isVisible()) return { ...result, status: 'login-required' };
    if (redirected()) return { ...result, status: 'redirected', observedUrl: page.url() };
    for (const image of images) {
      if (standalone || !image.loaded) continue;
      const responseUrl = imageResponses.get(networkUrl(image.url));
      image.loaded = Boolean(responseUrl);
      image.responseUrl = responseUrl;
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

async function verify(plan, browser) {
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

async function checkReceipt(planPath, receiptPath, expectedHash, allowLoopback = false) {
  // Duhem forwards stdout verbatim, including its trailing newline.
  expectedHash = expectedHash.trim();
  requireValue(digest.test(expectedHash), 'Expected the current invocation receipt digest');
  const planBytes = await readFile(planPath);
  const plan = JSON.parse(planBytes);
  validate(plan, allowLoopback);
  const file = await open(receiptPath, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
  try {
    const info = await file.stat();
    requireValue(info.isFile() && (info.mode & 0o777) === 0o600, 'Expected a private receipt file');
    const bytes = await file.readFile();
    requireValue(sha256(bytes) === expectedHash, 'Receipt differs from the current invocation');
    const receipt = JSON.parse(bytes);
    requireValue(receipt.planSha256 === sha256(planBytes) && receipt.scope === scope && receipt.verdict === 'verified' &&
      receipt.outputs.length === plan.outputs.length && receipt.outputs.every((output, index) =>
        output.id === plan.outputs[index].id && output.status === 'verified'), 'Receipt does not verify the listed plan outputs');
  } finally {
    await file.close();
  }
}

async function main(args) {
  const allowLoopback = args[0] === '--allow-loopback';
  const [planPath, receiptPath, ...extra] = allowLoopback ? args.slice(1) : args;
  if (planPath === '--check-receipt' && receiptPath && extra.length === 2) {
    await checkReceipt(receiptPath, ...extra, allowLoopback);
    process.stdout.write('verified-listed-outputs');
    return;
  }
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
  validate(plan, allowLoopback);
  const browser = await openBrowser();
  try {
    const outputs = await verify(plan, browser);
    const verified = outputs.every(output => output.status === 'verified');
    const receipt = JSON.stringify({
      edition: plan.edition, revision: plan.revision, observedAt: new Date().toISOString(), invocationId: randomUUID(),
      scope, planSha256: sha256(bytes),
      verifierSha256: sha256(await readFile(new URL(import.meta.url))),
      verdict: verified ? 'verified' : 'incomplete', outputs,
    }, null, 2) + '\n';
    await writeFile(receiptPath, receipt, { flag: 'wx', mode: 0o600 });
    if (verified) {
      const receiptHash = sha256(receipt);
      await checkReceipt(planPath, receiptPath, receiptHash, allowLoopback);
      console.log(receiptHash);
    }
    process.exitCode = verified ? 0 : 1;
  } finally {
    await browser.close();
  }
}

const entrypoint = process.argv[1];
if (entrypoint && existsSync(entrypoint) && realpathSync(entrypoint) === realpathSync(fileURLToPath(import.meta.url))) {
  main(process.argv.slice(2)).catch(() => {
    console.error('Audience verification could not run or write its private receipt. Check the plan, Chromium installation and receipt path.');
    process.exitCode = 2;
  });
}
