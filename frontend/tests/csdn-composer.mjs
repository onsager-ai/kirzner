import assert from 'node:assert/strict'
import { execFile, execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright-core'
import { fill } from '../csdn-composer/fill.js'

const fixture = fileURLToPath(new URL('./fixtures/csdn-composer/', import.meta.url))
const composer = fileURLToPath(new URL('../csdn-composer/', import.meta.url))
const editor = await readFile(join(fixture, 'editor.html'), 'utf8')
const syntheticOrigin = 'https://kirzner-csdn-fixture.invalid'
const destination = syntheticOrigin + '/md/'
const syntheticHost = 'ai.onsager.kirzner_csdn_fixture'
const productionOrigin = 'https://editor.csdn.net'
const draft = { title: 'Synthetic CSDN article', body: '## Synthetic Markdown\n\nFixture body.' }
const fixtureHost = join(fixture, 'native-host.py')
const temporary = await mkdtemp(join(tmpdir(), 'kirzner-csdn-fixture-'))

async function offline(context) {
  await context.route(/^https?:\/\//, async route => {
    const url = new URL(route.request().url())
    if (url.origin + url.pathname === destination && route.request().isNavigationRequest()) {
      await route.fulfill({ contentType: 'text/html', body: editor })
    } else {
      await route.abort()
    }
  })
}

async function sentinels(page, saves) {
  assert.equal(await page.locator('#draft-saves').textContent(), String(saves))
  assert.equal(await page.locator('#publish-clicks').textContent(), '0')
  assert.equal(await page.locator('#uploads').textContent(), '0')
}

function exerciseFill(page, url, expiresAt) {
  // Use the same serialized function passed to chrome.scripting.
  return page.evaluate(`(${fill.toString()})(...${JSON.stringify([url, expiresAt, draft])})`)
}

async function dom() {
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH })
  try {
    const context = await browser.newContext()
    await offline(context)
    const page = await context.newPage()
    for (const [query, expected, saves] of [
      ['', 'prepared', 0], ['?autosave', 'prepared', 2], ['?autosave&conflict', 'not_filled', 0],
      ['?autosave&duplicate', 'not_filled', 0], ['?autosave&missing', 'not_filled', 0],
      ['?autosave&replace', 'unknown', 1],
    ]) {
      const at = destination + query
      await page.goto(at)
      const result = await exerciseFill(page, at, Date.now() + 60_000)
      assert.equal(result, expected, query)
      await sentinels(page, saves)
      if (expected === 'prepared') {
        assert.equal(await page.getByLabel('Title').inputValue(), draft.title)
        assert.equal(await page.getByLabel('Markdown').inputValue(), draft.body)
        const matching = await exerciseFill(page, at, Date.now() + 60_000)
        assert.equal(matching, 'prepared')
        await sentinels(page, saves)
      }
    }
    await page.goto(destination + '?autosave')
    for (const [url, expiry] of [[destination, Date.now() + 60_000], [page.url(), Date.now() - 1]]) {
      const result = await exerciseFill(page, url, expiry)
      assert.equal(result, 'not_filled')
      await sentinels(page, 0)
    }
  } finally {
    await browser.close()
  }
}

function native(db, caller, request) {
  return new Promise((resolve, reject) => {
    const child = execFile('python3', [fixtureHost, db, caller], { encoding: 'buffer' }, (error, stdout) => {
      if (error) return reject(error)
      if (stdout.length === 0) return resolve(undefined)
      try {
        assert.equal(stdout.readUInt32LE(), stdout.length - 4)
        resolve(JSON.parse(stdout.subarray(4)))
      } catch (failure) {
        reject(failure)
      }
    })
    const body = Buffer.from(JSON.stringify(request))
    const length = Buffer.alloc(4)
    length.writeUInt32LE(body.length)
    child.stdin.end(Buffer.concat([length, body]))
  })
}

function seed(db, scenario) {
  execFileSync('python3', [fixtureHost, db, 'seed', scenario])
}

async function ledger(syntheticId) {
  const db = join(temporary, 'native-checks.sqlite')
  const caller = `chrome-extension://${syntheticId}/`
  const claim = { command: 'claim' }
  for (const scenario of [
    'expired', 'tampered', 'stale', 'wrong_account', 'missing_account', 'cancelled', 'unknown',
  ]) {
    seed(db, scenario)
    assert.deepEqual(await native(db, caller, claim), { state: scenario === 'unknown' ? 'unknown' : 'rejected' })
  }
  seed(db, 'ok')
  assert.equal(await native(db, 'chrome-extension://wrong/', claim), undefined)
  const responses = await Promise.all([native(db, caller, claim), native(db, caller, claim)])
  assert.deepEqual(responses.map(reply => reply.state).sort(), ['claimed', 'unknown'])
  const issued = responses.find(reply => reply.state === 'claimed')
  assert.equal(issued.title, draft.title)
  assert.equal(issued.body, draft.body)
  assert.equal(issued.destination, destination)
  assert.deepEqual(await native(db, caller, claim), { state: 'unknown' })
  const receipt = { command: 'receipt', grant: issued.grant, outcome: 'prepared' }
  assert.deepEqual(await native(db, caller, { ...receipt, grant: 'wrong' }), { state: 'rejected' })
  assert.deepEqual(await native(db, caller, receipt), { state: 'prepared' })
  assert.deepEqual(await native(db, caller, receipt), { state: 'prepared' })
  assert.deepEqual(await native(db, caller, { ...receipt, outcome: 'not_filled' }), { state: 'rejected' })
  assert.deepEqual(await native(db, caller, claim), { state: 'rejected' })
}

async function visibleExtension(manifest, key) {
  const extension = join(temporary, 'extension')
  const config = join(temporary, 'config')
  const profile = join(temporary, 'profile')
  const db = join(temporary, 'extension.sqlite')
  const launcher = join(temporary, 'native-host')
  await cp(composer, extension, { recursive: true })
  await writeFile(join(extension, 'manifest.json'), JSON.stringify({
    ...manifest,
    name: 'Kirzner CSDN Composer (synthetic fixture)',
    key: key.key,
    optional_host_permissions: [syntheticOrigin + '/*'],
  }))
  await writeFile(join(extension, 'target.js'), `
    export const synthetic = true
    export const origin = '${syntheticOrigin}'
    export const destination = '${destination}'
    export const host = '${syntheticHost}'
    export const permission = { origins: [origin + '/*'] }
  `)
  const quote = value => "'" + value.replaceAll("'", "'\"'\"'") + "'"
  await writeFile(launcher,
    `#!/bin/sh\nexec python3 ${quote(fixtureHost)} ${quote(db)} "$@"\n`, { mode: 0o700 })
  for (const product of ['chromium', 'google-chrome-for-testing']) {
    const hosts = join(config, product, 'NativeMessagingHosts')
    await mkdir(hosts, { recursive: true })
    await writeFile(join(hosts, syntheticHost + '.json'), JSON.stringify({
      name: syntheticHost, description: 'Kirzner synthetic CSDN fixture', type: 'stdio',
      path: launcher, allowed_origins: [`chrome-extension://${key.id}/`],
    }))
  }

  const context = await chromium.launchPersistentContext(profile, {
    channel: 'chromium',
    executablePath: process.env.CHROMIUM_PATH,
    headless: false,
    args: [
      '--disable-background-networking',
      `--disable-extensions-except=${extension}`,
      `--load-extension=${extension}`,
    ],
    env: { ...process.env, CHROME_CONFIG_HOME: config, XDG_CONFIG_HOME: config },
  })
  try {
    await offline(context)
    const worker = context.serviceWorkers()[0] ?? await context.waitForEvent('serviceworker')
    assert.equal(new URL(worker.url()).hostname, key.id)
    const page = context.pages()[0] ?? await context.newPage()
    for (const [query, scenario, expected, saves] of [
      ['?autosave', 'ok', 'prepared', 2],
      ['', 'ok', 'prepared', 0],
      ['?autosave&conflict', 'ok', 'not_filled', 0],
      ['?autosave', 'wrong_account', 'unused', 0],
      ['?autosave&replace', 'ok', 'unknown', 1],
    ]) {
      seed(db, scenario)
      await page.goto(destination + query)
      await page.bringToFront()
      process.stdout.write(`Synthetic case ${query || '(no autosave)'} / ${scenario}. Open the fixture from the toolbar, click Fill, and Allow if prompted.\n`)
      const review = await context.waitForEvent('page', {
        predicate: candidate => candidate.url().startsWith(`chrome-extension://${key.id}/compose.html`) ||
          candidate.url() === 'about:blank',
        timeout: 120_000,
      })
      await review.waitForURL(`chrome-extension://${key.id}/compose.html?**`)
      const message = {
        prepared: 'Title and Markdown prepared',
        not_filled: 'The composer did not fill any fields',
        unused: 'The composer did not fill any fields',
        unknown: 'The preparation outcome is unknown',
      }[expected]
      await review.getByRole('status').filter({ hasText: message }).waitFor({ timeout: 60_000 })
      assert.equal(execFileSync('python3', [fixtureHost, db, 'outcome'], { encoding: 'utf8' }).trim(), expected)
      await sentinels(page, saves)
      if (expected === 'prepared') {
        assert.equal(await page.getByLabel('Title').inputValue(), draft.title)
        assert.equal(await page.getByLabel('Markdown').inputValue(), draft.body)
      }
      assert.equal(await worker.evaluate(async origins => chrome.permissions.contains({ origins }),
        [syntheticOrigin + '/*']), false)
      assert.equal(await worker.evaluate(async origins => chrome.permissions.contains({ origins }),
        [productionOrigin + '/*']), false)
      await review.close()
    }
    process.stdout.write('Synthetic extension, native host, DOM, receipts and permission cleanup passed.\n')
  } finally {
    await context.close()
  }
}

try {
  const manifest = JSON.parse(await readFile(join(composer, 'manifest.json'), 'utf8'))
  const key = JSON.parse(await readFile(join(fixture, 'extension-key.json'), 'utf8'))
  assert.deepEqual(manifest.optional_host_permissions, [productionOrigin + '/*'])
  assert.deepEqual(manifest.permissions, ['alarms', 'nativeMessaging', 'scripting'])
  assert.ok(!manifest.host_permissions && !manifest.externally_connectable && !manifest.content_scripts)
  const extensionId = createHash('sha256').update(Buffer.from(manifest.key, 'base64')).digest('hex')
    .slice(0, 32).replace(/./g, c => String.fromCharCode(97 + parseInt(c, 16)))
  assert.equal(extensionId, 'liicegaikemacldahcggmdehleejdiac')
  assert.notEqual(extensionId, key.id)
  if (process.argv.includes('--extension')) {
    await visibleExtension(manifest, key)
  } else {
    await ledger(key.id)
    await dom()
    process.stdout.write('Synthetic native host and DOM fixture passed. Live CSDN and extension permission prompts were not exercised.\n')
  }
} finally {
  await rm(temporary, { recursive: true, force: true })
}
