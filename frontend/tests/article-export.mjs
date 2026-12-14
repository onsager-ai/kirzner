import assert from 'node:assert/strict'
import { mkdir, readFile } from 'node:fs/promises'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { chromium } from 'playwright-core'

const root = process.env.KIRZNER_ARTICLE_EXPORT_BROWSER_DIR
assert(root, 'Expected generated CLI packages')
const screenshots = join(root, 'screenshots')
await mkdir(screenshots, { recursive: true })
const viewports = [360, 390, 728, 1280].map(width => ({ width, height: width === 1280 ? 800 : 844 }))
const diff = ['@@ -1,2 +1,2 @@', '     keep  this context aligned', '-\told  value', '+\tnew  value'].join('\n')
const inline = 'inline  code\twith a tab'
const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM_PATH || chromium.executablePath(),
})

async function capture(page, profile, colorScheme, { width, height }) {
  if (width !== 390 && width !== 1280) return
  await page.evaluate(() => scrollTo(0, 0))
  await page.screenshot({ path: join(screenshots, `${profile}-${colorScheme}-${width}x${height}.png`) })
}

try {
  for (const colorScheme of ['light', 'dark']) {
    const context = await browser.newContext({ viewport: { width: 390, height: 844 }, colorScheme, offline: true })
    await context.addInitScript(() => {
      // Capture the actual ClipboardItem payload while bypassing OS clipboard permissions.
      window.ClipboardItem = class {
        constructor(blobs) { this.blobs = blobs }
      }
      Object.defineProperty(navigator, 'clipboard', { value: {
        write: async ([item]) => {
          window.copied = {}
          for (const [type, promised] of Object.entries(item.blobs)) {
            const blob = await promised
            window.copied[type] = type === 'image/png' ? blob.size : await blob.text()
          }
        },
        writeText: async text => { window.copied = { 'text/plain': text } },
      } })
    })
    const page = await context.newPage()
    const external = []
    const errors = []
    page.on('request', request => {
      if (/^https?:/.test(request.url())) external.push(request.url())
    })
    page.on('pageerror', error => errors.push(`${page.url()}: ${error.message}`))
    page.on('console', message => {
      if (message.type() === 'error') errors.push(`${page.url()}: ${message.text()}`)
    })
    await page.goto(pathToFileURL(join(root, 'wechat', 'article.html')).href)
    const article = page.locator('#article')
    assert.match(await page.locator('header > p').first().innerText(), /original link/i)
    assert.match(await page.locator('#wechat-body-size').innerText(), /Estimated visible characters: \d+\. Article-body HTML: \d+ bytes\./)
    assert.equal(await page.locator('#wechat-size-warning').count(), 0)
    assert.equal(await article.locator('blockquote').first().locator('strong').innerText(), '⚠️ Quoted warning')
    assert.equal(await article.locator('table').count(), 1)
    assert.equal(await article.locator('img').count(), 2)
    assert.equal(await article.locator('a').count(), 2)
    assert.equal(await article.locator('ol').getAttribute('start'), '3')
    assert.equal(await article.locator('li').filter({ has: page.locator('pre') }).locator('section').count(), 2)
    for (const viewport of viewports) {
      await page.setViewportSize(viewport)
      const layout = await article.evaluate(node => {
        const css = selector => getComputedStyle(node.querySelector(selector))
        const table = node.querySelector('table').parentElement
        const pre = node.querySelector('pre')
        return {
          overflow: Math.max(document.documentElement.scrollWidth - innerWidth, node.scrollWidth - node.clientWidth),
          tableOverflow: table.scrollWidth - table.clientWidth,
          codeOverflow: pre.scrollWidth - pre.clientWidth,
          tableScroll: getComputedStyle(table).overflowX,
          header: css('th').backgroundColor,
          text: css('p').fontSize,
          inline: css('p code').fontSize,
          code: css('pre code').fontSize,
          sup: css('sup').fontSize,
          supAlignment: css('sup').verticalAlign,
          tableText: css('td').fontSize,
          foreground: css('p').color,
          anchor: css('a').color,
        }
      })
      assert(layout.overflow <= 0, JSON.stringify(layout))
      assert.equal(layout.tableScroll, 'auto')
      if (viewport.width < 400) assert(layout.tableOverflow > 0 && layout.codeOverflow > 0, JSON.stringify(layout))
      assert.equal(layout.header, 'rgba(128, 128, 128, 0.12)')
      assert.equal(layout.text, '14px')
      assert.equal(layout.inline, '14px')
      assert.equal(layout.code, '13px')
      assert.equal(layout.sup, '11px')
      assert.equal(layout.supAlignment, 'super')
      assert.equal(layout.tableText, '14px')
      assert.equal(layout.foreground, colorScheme === 'dark' ? 'rgb(255, 255, 255)' : 'rgb(0, 0, 0)')
      assert.equal(layout.anchor, colorScheme === 'dark' ? 'rgb(145, 192, 255)' : 'rgb(36, 94, 157)')
      await capture(page, 'wechat', colorScheme, viewport)
    }

    await page.getByRole('button', { name: 'Copy body' }).click()
    await page.getByRole('status').filter({ hasText: 'Body copied.' }).waitFor()
    const body = await page.evaluate(() => window.copied)
    assert.match(body['text/html'], /<table/)
    assert.doesNotMatch(body['text/html'], /Download cover|Copy body/)
    assert.match(body['text/plain'], /Quoted warning/)
    await page.getByRole('button', { name: 'Copy Title' }).click()
    assert.equal(await page.evaluate(() => window.copied['text/plain']), 'Synthetic 出版 handoff')
    assert.equal(await page.locator('#digest-count').innerText(), '7/120 characters')
    await page.getByRole('button', { name: 'Copy cover' }).click()
    await page.getByRole('status').filter({ hasText: 'Cover copied as PNG.' }).waitFor()
    assert(await page.evaluate(() => window.copied['image/png']) > 0)
    const downloadEvent = page.waitForEvent('download')
    await page.getByRole('link', { name: 'Download cover' }).click()
    const download = await downloadEvent
    assert.equal(download.suggestedFilename(), '001.png')
    assert.deepEqual(await readFile(await download.path()), await readFile(join(root, 'wechat', 'assets/001.png')))

    await page.goto(pathToFileURL(join(root, 'x', 'article.html')).href)
    assert.equal(await article.locator('[data-export-marker]').count(), 2)
    assert.equal(await article.locator('table, img').count(), 0)
    assert.equal(await page.locator('#wechat-body-size').count(), 0)
    const diffBlock = article.locator('blockquote').filter({ hasText: '@@ -1,2 +1,2 @@' })
    for (const viewport of viewports) {
      await page.setViewportSize(viewport)
      await capture(page, 'x', colorScheme, viewport)
      assert.equal(await diffBlock.innerText(), diff)
      assert.equal(await article.locator('p code').innerText(), inline)
      const overflow = await article.evaluate(node =>
        Math.max(document.documentElement.scrollWidth - innerWidth, node.scrollWidth - node.clientWidth),
      )
      assert(overflow <= 0, `X Article overflows by ${overflow}px at ${viewport.width}px`)

      // Wait for a fresh copy on each viewport.
      await page.evaluate(() => { window.copied = undefined })
      await page.getByRole('button', { name: 'Copy body' }).click()
      await page.waitForFunction(() => window.copied?.['text/plain'])
      const payload = await page.evaluate(() => window.copied)
      assert(`\n${payload['text/plain']}\n`.includes(`\n${diff}\n`), JSON.stringify(payload['text/plain']))
      assert(payload['text/plain'].includes(inline))
      assert.match(payload['text/html'], /<h2>.*\[IMAGE 2\].*本文首发于/s)
      const pasted = await page.evaluate(html => {
        const container = document.createElement('div')
        container.innerHTML = html
        document.body.append(container)
        try {
          return {
            diff: Array.from(container.querySelectorAll('blockquote'))
              .find(node => node.textContent.startsWith('@@ -1,2 +1,2 @@')).innerText,
            inline: container.querySelector('p code').innerText,
          }
        } finally {
          container.remove()
        }
      }, payload['text/html'])
      assert.deepEqual(pasted, { diff, inline })
    }
    assert.deepEqual(errors, [])
    assert.deepEqual(external, [])
    await context.close()
  }
} finally {
  await browser.close()
}
console.log('Synthetic offline article export checks passed in light and dark mode')
