import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdir, writeFile } from 'node:fs/promises'
import { chromium, webkit } from 'playwright-core'
import { withOwnerFixture } from './owner-fixture.mjs'

const productPin = 'f8de2978f984ab9eec45907da8e81187736b8145'
const pin = 'a9ab6c769af84677d47409ff3aa507e4532c70b5'
const sha256 = '083a088d18f1cda8feb511fc01548e7df0859f2e4ca00dbf74098de7af25ba43'
const viewport = { width: 390, height: 844 }
const artifacts = 'frontend/test-results'
const expectedPaths = [
  { path: '/blog/synthetic', views: '52' },
  { path: '/blog/secondary', views: '19' },
]
// From the SQLite seed: 7+2+1+0 yesterday; 9+3+2+1 and 77+0+0+0 today.
const expectedActivity = {
  yesterday: { 'Blog Views': '7', 'Bluesky Interactions': '10', 'Tracked Posts': '1' },
  today: { 'Blog Views': '—', 'Bluesky Interactions': '92', 'Tracked Posts': '2' },
}
const expectedMarks = { bar: 1, point: 2, line: 1, dot: 2 }
const rangeGroup = '[aria-label="Chart date range"]'
const activeRange = rangeGroup + ' button[aria-pressed="true"]'
const badges = '.badge'
const breakdownName = /add breakdown|break down by|add dimension/i

class MissingBreakdown extends Error {}

async function loadChecker() {
  const url = 'https://raw.githubusercontent.com/onsager-ai/onsager/' + pin + '/checks/ui/analytics.mjs'
  const response = await fetch(url, { signal: AbortSignal.timeout(15000) })
  assert(response.ok, 'Pinned UI-29 checker download returned HTTP ' + response.status)
  const bytes = Buffer.from(await response.arrayBuffer())
  assert.equal(createHash('sha256').update(bytes).digest('hex'), sha256, 'UI-29 checker checksum')
  const { assertAnalyticsBreakdowns } = await import('data:text/javascript;base64,' + bytes.toString('base64'))
  assert.equal(typeof assertAnalyticsBreakdowns, 'function')
  return assertAnalyticsBreakdowns
}

function breakdownControls(surface) {
  return surface.getByRole('button', { name: breakdownName })
    .or(surface.getByRole('combobox', { name: breakdownName }))
}

async function observeControls(surface) {
  return {
    visibleControls: await surface.locator('button:visible, a:visible, [role="combobox"]:visible').allTextContents(),
    breakdownControls: await breakdownControls(surface).count(),
    visibleBadges: await surface.locator(badges + ':visible').allTextContents(),
    infoControls: await surface.getByRole('button', { name: /^(info|comparison info|about this comparison)$/i }).count(),
  }
}

function dimension(label, segment, expectedValue) {
  // The pin has no add control. Describe the intended interaction and stop there
  // if it is absent. The downstream selectors express the expected UI contract.
  return {
    async add(_page, chart) {
      const control = breakdownControls(chart)
      if (await control.count() === 0) throw new MissingBreakdown('Add breakdown control is missing for ' + label)
      await control.click({ timeout: 5000 })
      await chart.page().getByRole('menuitem', { name: label, exact: true }).click({ timeout: 5000 })
    },
    added: '[role="group"][aria-label="' + label + '"]',
    dimension: 'h3',
    dimensionLabel: label,
    segment: 'button',
    segmentLabel: segment,
    segmentValue: 'strong',
    expectedValue,
    detail: '[role="dialog"]',
    detailLabel: 'h2',
    filter: {
      key: 'Chart date range',
      value: '7d',
      keyAttribute: 'aria-label',
      before: { key: rangeGroup, value: activeRange },
      after: { key: rangeGroup, value: activeRange },
    },
  }
}

function checkerBindings(url, prepare) {
  return {
    inventory: {
      monitoring: {
        activity: { dimensions: ['path'], comparisons: [] },
        topBlogPaths: { dimensions: ['project'], comparisons: [] },
      },
    },
    routes: {
      monitoring: {
        url,
        ready: '.activity-plot',
        prepare,
        charts: '.chart-card, .monitoring-panels .card',
        bindings: {
          activity: {
            selector: '.chart-card',
            populated: '.chart-tooltip dl > div:first-child dd',
            expectedValue: expectedActivity.yesterday['Blog Views'],
            badges,
            dimensions: { path: dimension('Path', '/blog/synthetic', '7') },
            comparisons: {},
          },
          topBlogPaths: {
            selector: '[data-monitoring-pane="paths"]',
            populated: '.monitoring-path:first-child strong',
            expectedValue: expectedPaths[0].views,
            badges,
            dimensions: { project: dimension('Project', 'Synthetic blog', '71') },
            comparisons: {},
          },
        },
      },
    },
  }
}

async function inspect(page, origin, token, dates, evidence, save, stem) {
  const url = origin + '/monitoring?range=7d'
  const range = page.locator(activeRange)
  const plot = page.locator('.activity-plot')
  const chart = page.locator('.chart-card')
  const paths = page.getByRole('region', { name: 'Top Blog Paths', exact: true })
  const tooltip = chart.locator('.chart-tooltip')
  const series = page.locator('.mobile-series-fold')
  const unlock = async () => {
    await page.getByLabel('Owner token', { exact: true }).fill(token)
    const [response] = await Promise.all([
      page.waitForResponse(response => response.url() === origin + '/api/monitoring/summary' &&
        response.request().method() === 'GET'),
      page.getByRole('button', { name: 'Unlock session', exact: true }).tap(),
    ])
    assert.equal(response.status(), 200, 'Real loopback Monitoring summary HTTP status')
    await plot.waitFor()
    return response.json()
  }

  const readTooltip = () => tooltip.evaluate(element => ({
    date: element.querySelector('strong').innerText,
    values: Object.fromEntries([...element.querySelectorAll('dl > div')].map(row => [
      row.querySelector('dt').innerText, row.querySelector('dd').innerText,
    ])),
  }))

  await page.goto(url)
  const summary = await unlock()
  const marks = Object.fromEntries(await Promise.all(Object.keys(expectedMarks).map(async name => [
    name, await plot.locator('.chart-' + name).count(),
  ])))
  await plot.press('ArrowLeft')
  await tooltip.waitFor()
  const today = await readTooltip()
  await plot.press('ArrowLeft')
  const yesterday = await readTooltip()
  const rankedPaths = await paths.locator('.monitoring-path').evaluateAll(rows => rows.map(row => ({
    path: row.querySelector('code').innerText,
    views: row.querySelector('strong').innerText,
  })))
  const comparisons = {
    account: summary.accounts.find(account => account.platform === 'bluesky')?.wow,
    path: summary.page_views.find(path => path.request_path === '/blog/synthetic')?.wow,
  }
  const activityControls = await observeControls(chart)
  const pathControls = await observeControls(paths)
  const pathDrillTargets = await paths.locator('.monitoring-path :is(a, button, [role="link"], [role="button"]):visible').count()
  const chartDrillTargets = await plot.locator(':is(a, button, [role="link"], [role="button"]):visible').count()
  const findings = (controls, drillTargets) => ({
    controls,
    dimensionAdd: controls.breakdownControls === 0 ? 'missing' : 'present',
    drillTargets,
    drill: controls.breakdownControls === 0 && drillTargets === 0 ? 'unavailable' : 'not exercised',
    filterPersistenceOnDrill: controls.breakdownControls === 0 && drillTargets === 0 ? 'untestable' : 'not exercised',
  })
  const comparison = (controls, reason) => {
    const rendered = controls.visibleBadges.length > 0 || controls.infoControls > 0
    return { applicable: rendered, reason: rendered ? 'A comparison badge or Info control is visible.' : reason }
  }
  evidence.range = await range.innerText()
  evidence.summary = { method: 'GET', path: '/api/monitoring/summary', status: 200, intercepted: false, comparisons }
  evidence.surfaces = {
    activity: {
      actual: { marks, today, yesterday },
      ...findings(activityControls, chartDrillTargets),
      comparison: comparison(activityControls, 'Activity plots daily totals. The API has account and path deltas.'),
    },
    topBlogPaths: {
      actual: rankedPaths,
      ...findings(pathControls, pathDrillTargets),
      comparison: comparison(pathControls, 'The 7d views label names the current metric window. The API also supplies its change.'),
    },
  }
  await save()
  await page.screenshot({ path: stem + '.png', fullPage: true, animations: 'disabled' })
  evidence.screenshot = stem.split('/').at(-1) + '.png'
  await save()

  assert.equal(evidence.range, '7d')
  assert.deepEqual(marks, expectedMarks)
  const dateLabel = date => new Intl.DateTimeFormat('en', {
    month: 'short', day: 'numeric', timeZone: 'UTC',
  }).format(new Date(date)) + ' UTC'
  assert.deepEqual(today, { date: dateLabel(dates.today), values: expectedActivity.today })
  assert.deepEqual(yesterday, { date: dateLabel(dates.yesterday), values: expectedActivity.yesterday })
  assert.deepEqual(rankedPaths, expectedPaths)
  assert.equal(comparisons.account?.followers, 11)
  assert.equal(comparisons.path?.pageviews_7d, 8)
  evidence.populatedValues = 'verified'

  await plot.press('Escape')
  await series.locator('summary').tap()
  await series.getByRole('button', { name: 'Tracked Posts', exact: true }).tap()
  await paths.locator('.mobile-monitoring-fold summary').tap()
  await paths.getByRole('button', { name: 'Attention & Replies', exact: true }).tap()
  await page.waitForURL(current => current.searchParams.get('panel') === 'replies' &&
    current.searchParams.get('range') === '7d' && current.searchParams.get('series') === 'tracked_posts')
  const selectedUrl = page.url()
  const replies = page.getByRole('region', { name: 'Attention & Replies', exact: true })
  const tab = name => page.locator('.mobile-nav').getByRole('link', { name, exact: true })
  await tab('Queue').tap()
  await page.waitForURL(origin + '/')
  await tab('Monitoring').tap()
  await page.waitForURL(selectedUrl)
  await replies.waitFor()
  await series.locator('summary').tap()
  evidence.ordinaryPersistence = {
    action: 'Left Monitoring for Queue and returned via mobile navigation',
    panel: await replies.getByRole('heading').innerText(),
    range: await range.innerText(),
    trackedPostsPressed: await series.getByRole('button', { name: 'Tracked Posts', exact: true }).getAttribute('aria-pressed'),
  }
  await save()
  assert.deepEqual(evidence.ordinaryPersistence, {
    action: 'Left Monitoring for Queue and returned via mobile navigation',
    panel: 'Attention & Replies',
    range: '7d',
    trackedPostsPressed: 'false',
  })

  return checkerBindings(url, async () => {
    await unlock()
    await plot.press('ArrowLeft')
    await plot.press('ArrowLeft')
    await tooltip.waitFor()
  })
}

let checker
await mkdir(artifacts, { recursive: true })
await withOwnerFixture(async ({ origin, token, seedMonitoring }) => {
  const dates = seedMonitoring({ extraRankedPath: true })
  for (const engine of [chromium, webkit]) {
    const name = engine.name()
    const stem = artifacts + '/ui29-monitoring-390-' + name
    const evidence = {
      synthetic: true,
      productPin,
      workflowHead: process.env.GITHUB_SHA,
      browser: name,
      viewport,
      expected: { marks: expectedMarks, activity: expectedActivity, rankedPaths: expectedPaths },
      checker: { pin, sha256, verdict: 'not run' },
    }
    const save = () => writeFile(stem + '.json', JSON.stringify(evidence, null, 2) + '\n')
    let browser
    try {
      browser = await engine.launch()
      const page = await browser.newPage({ viewport, hasTouch: true, colorScheme: 'light' })
      page.setDefaultTimeout(5000)
      const bindings = await inspect(page, origin, token, dates, evidence, save, stem)
      evidence.checker.verdict = 'started'
      checker ??= loadChecker()
      const assertAnalyticsBreakdowns = await checker
      try {
        const observations = await assertAnalyticsBreakdowns(page, bindings)
        Object.assign(evidence.checker, { verdict: 'pass', observations })
      } catch (error) {
        if (!(error instanceof MissingBreakdown)) throw error
        Object.assign(evidence.checker, { verdict: 'fail', reason: error.message })
        console.log(name + ' UI-29 evidence: ' + error.message)
      }
    } catch (error) {
      const reason = error.message.replaceAll(token, '[redacted]')
      if (evidence.checker.verdict === 'started') {
        Object.assign(evidence.checker, { verdict: 'technical error', reason })
      }
      evidence.technicalFailure = reason
      process.exitCode = 1
      console.error(name + ' UI-29 technical failure: ' + reason)
    } finally {
      await save()
      await browser?.close()
    }
  }
})
