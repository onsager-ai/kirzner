import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'

const origin = 'https://wechat-draft.fixture.invalid'
const draftBoxUrl = origin + '/draft-box'
const draftUrl = id => draftBoxUrl + '/' + encodeURIComponent(id)
const editorUrl = key => origin + '/editor?key=' + encodeURIComponent(key)
const normalize = value => value.replace(/\s+/g, ' ').trim()

const assets = {
  cover: {
    png: 'iVBORw0KGgoAAAANSUhEUgAAAAQAAAADCAIAAAA7ljmRAAAAEElEQVR4nGNQ8u+AIwacHADe+Qut/H6abgAAAABJRU5ErkJggg==',
    size: [4, 3], pixel: [34, 79, 136, 255], alt: 'Synthetic blue cover',
  },
  first: {
    png: 'iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAIAAAA2iEnWAAAAEElEQVR4nGPYauIFRAwoFABOJAcztcS4RwAAAABJRU5ErkJggg==',
    size: [2, 3], pixel: [181, 52, 74, 255], alt: 'Synthetic red chart', caption: 'First figure: starting point',
  },
  second: {
    png: 'iVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAIAAAASFvFNAAAAEElEQVR4nGMwqIuCIAY4CwA8+AYxZSB85wAAAABJRU5ErkJggg==',
    size: [3, 2], pixel: [48, 126, 90, 255], alt: 'Synthetic green chart', caption: 'Second figure: final result',
  },
}
const assetUrl = name => '/assets/' + name + '.png'
const scriptData = value => JSON.stringify(value).replaceAll('<', '\\u003c')

function editorPage(key, scenario) {
  const populated = scenario === 'populated conflict' ? 'SYNTHETIC existing draft' : ''
  return `<label>Title <input id="title" value="${populated}"></label>
    <label>Summary <input id="summary"></label>
    <img id="cover" hidden>
    <div id="body" role="textbox" aria-label="Body" contenteditable="true" style="min-height: 2em">${populated}</div>
    <button id="save">Save Draft</button><output aria-label="Save outcome"></output>
    <output id="saved-id" aria-label="Saved draft ID"></output>
    <script>
      const save = document.querySelector('#save')
      const outcome = document.querySelector('[aria-label="Save outcome"]')
      save.addEventListener('click', async () => {
        save.disabled = true
        outcome.value = 'Saving'
        document.querySelector('#saved-id').value = ''
        const cover = document.querySelector('#cover')
        try {
          const response = await fetch('/save-draft', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
              key: ${scriptData(key)},
              title: document.querySelector('#title').value,
              summary: document.querySelector('#summary').value,
              body: document.querySelector('#body').innerHTML,
              digest: document.querySelector('#body').dataset.digest,
              cover: { src: cover.getAttribute('src'), alt: cover.alt },
            }),
          })
          const { id } = await response.json()
          document.querySelector('#saved-id').value = id
          outcome.value = 'Acknowledged'
          save.disabled = false
        } catch {
          outcome.value = 'Unknown'
        }
      })
    </script>`
}

function draftBoxPage(rows) {
  return `<h1>Draft Box</h1><ul aria-label="Drafts"></ul>
    ${rows.length ? '' : '<p>No saved draft</p>'}
    <script>
      for (const { id, key, title } of ${scriptData(rows)}) {
        const row = document.createElement('li')
        row.dataset.editorKey = key
        const link = document.createElement('a')
        link.href = '/draft-box/' + encodeURIComponent(id)
        link.textContent = id
        row.append(title + ' ', link)
        document.querySelector('ul').append(row)
      }
    </script>`
}

function savedDraftPage(record, scenario) {
  return `<article aria-label="Saved draft">
    <h1></h1><p id="summary"></p><img id="cover"><div id="body"></div>
    <code id="draft-id"></code><code id="digest"></code>
  </article>
  <script>
    const record = ${scriptData(record)}
    const scenario = ${scriptData(scenario)}
    document.querySelector('h1').textContent = scenario === 'changed saved title' ? 'SYNTHETIC changed title' : record.title
    document.querySelector('#summary').textContent = record.summary
    document.querySelector('#draft-id').textContent = scenario === 'different saved draft ID'
      ? 'synthetic-other-draft' : scenario === 'missing saved draft ID' ? '' : record.id
    document.querySelector('#digest').textContent = scenario === 'different saved package digest' ? '0'.repeat(64) : record.digest
    Object.assign(document.querySelector('#cover'), record.cover)

    // The fixture wraps saved content when reopening it. The verifier checks the rendered result.
    const content = document.createElement('section')
    content.innerHTML = scenario === 'changed saved body' ? '<p>SYNTHETIC changed body</p>' : record.body
    document.querySelector('#body').append(content)
    if (scenario === 'lost heading style') content.querySelector('h2').style.fontSize = '12px'
    if (scenario === 'swapped figure images') {
      const [first, second] = content.querySelectorAll('figure img')
      const firstSrc = first.src
      first.src = second.src
      second.src = firstSrc
    }
    if (scenario === 'missing figure image') content.querySelector('figure img').remove()
  </script>`
}

// Storage belongs to one synthetic case and is shared only by its routed browser contexts.
function createDraftBox(browser, targetKey, scenario) {
  const rows = new Map()
  const saves = []
  return {
    saves,
    async inFreshContext(run, { clipboard = false } = {}) {
      const context = await browser.newContext({ serviceWorkers: 'block' })
      const unexpected = []
      try {
        if (clipboard) await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin })
        await context.route('**/*', async route => {
          const request = route.request()
          const url = new URL(request.url())
          if (url.origin === origin) {
            const html = (body, status = 200) => route.fulfill({
              status, contentType: 'text/html; charset=utf-8',
              body: `<!doctype html><link rel="icon" href="data:,">${body}`,
            })
            if (request.method() === 'GET') {
              if (url.pathname === '/editor') {
                const key = url.searchParams.get('key')
                return html(editorPage(key, key === targetKey ? scenario : ''))
              }
              if (url.pathname === '/draft-box') return html(draftBoxPage([...rows.values()]))
              if (url.pathname.startsWith('/draft-box/')) {
                const record = rows.get(decodeURIComponent(url.pathname.slice('/draft-box/'.length)))
                return record
                  ? html(savedDraftPage(record, record.key === targetKey ? scenario : ''))
                  : html('<h1>Draft not found</h1>', 404)
              }
              for (const [name, asset] of Object.entries(assets)) {
                if (url.pathname === assetUrl(name)) {
                  return route.fulfill({ contentType: 'image/png', body: Buffer.from(asset.png, 'base64') })
                }
              }
            }
            if (request.method() === 'POST' && url.pathname === '/save-draft') {
              const input = request.postDataJSON()
              const firstTargetSave = input.key === targetKey && !saves.includes(targetKey)
              saves.push(input.key)
              const record = { ...input, id: 'synthetic-wechat-draft-' + randomUUID() }
              if (firstTargetSave && scenario === 'lost response without commit') return route.abort()
              if (!firstTargetSave || scenario !== 'save acknowledged without persistence') rows.set(record.id, record)
              if (firstTargetSave && scenario === 'lost response after commit') return route.abort()
              return route.fulfill({ json: { id: record.id } })
            }
          }
          unexpected.push(request.method() + ' ' + request.url())
          return route.abort()
        })
        const page = await context.newPage()
        page.setDefaultTimeout(12_000)
        return await run(page)
      } finally {
        await context.close()
        assert.deepEqual(unexpected, [], 'every synthetic editor request must be fulfilled locally')
      }
    },
  }
}

async function fillEditor(page, draft) {
  await page.getByRole('textbox', { name: 'Title' }).fill(draft.title)
  await page.getByRole('textbox', { name: 'Summary' }).fill(draft.summary)
  const body = page.getByRole('textbox', { name: 'Body' })
  const expectedText = await page.evaluate(async html => {
    await navigator.clipboard.write([new ClipboardItem({ 'text/html': new Blob([html], { type: 'text/html' }) })])
    return new DOMParser().parseFromString(html, 'text/html').body.textContent
  }, draft.html)
  await body.click()
  await body.press('Control+V')
  assert.equal(normalize(await body.innerText()), normalize(expectedText), 'pasted package text')

  // Model the editor's image attachment step with fixture-owned assets.
  await body.evaluate((node, { digest, cover, figures }) => {
    node.dataset.digest = digest
    Object.assign(document.querySelector('#cover'), cover, { hidden: false })
    for (const { caption, ...image } of figures) {
      const figure = document.createElement('figure')
      const figcaption = document.createElement('figcaption')
      figcaption.textContent = caption
      figure.append(Object.assign(new Image(), image), figcaption)
      node.append(figure)
    }
  }, {
    digest: draft.digest,
    cover: { src: assetUrl('cover'), alt: assets.cover.alt },
    figures: draft.figures.map(name => ({ src: assetUrl(name), alt: assets[name].alt, caption: assets[name].caption })),
  })
  const text = normalize([expectedText, ...draft.figures.map(name => assets[name].caption)].join(' '))
  const content = await inspectContent(body)
  assertContent(content, draft)
  assert.equal(content.text, text, 'prepared text including captions')
  return text
}

async function inspectContent(body) {
  return body.evaluate(async node => {
    async function inspectImage(img) {
      if (!img) return null
      await img.decode()
      const size = [img.naturalWidth, img.naturalHeight]
      const canvas = Object.assign(document.createElement('canvas'), { width: size[0], height: size[1] })
      const context = canvas.getContext('2d')
      context.drawImage(img, 0, 0)
      return { alt: img.alt, size, pixels: [...context.getImageData(0, 0, ...size).data] }
    }

    const heading = node.querySelector('h2')
    const digest = [...node.querySelectorAll('strong, b, span')].find(element => element.textContent === 'digest')
    const cover = node.ownerDocument.querySelector('#cover')
    const figures = await Promise.all([...node.querySelectorAll('figure')].map(async figure => {
      const image = figure.querySelector(':scope > img')
      const caption = figure.querySelector(':scope > figcaption')
      return {
        caption: caption?.textContent,
        image: await inspectImage(image),
        top: figure.getBoundingClientRect().top,
        captionBelowImage: Boolean(image && caption && caption.getBoundingClientRect().top >= image.getBoundingClientRect().bottom),
      }
    }))
    return {
      text: node.innerText.replace(/\s+/g, ' ').trim(),
      heading: heading?.textContent,
      headingSize: heading && getComputedStyle(heading).fontSize,
      digestWeight: digest && Number(getComputedStyle(digest).fontWeight),
      list: [...node.querySelectorAll('ul > li')].map(element => element.textContent.trim()),
      code: node.querySelector('pre')?.textContent.trim(),
      cover: await inspectImage(cover),
      coverBeforeBody: cover.getBoundingClientRect().bottom <= node.getBoundingClientRect().top,
      figures,
    }
  })
}

function assertImage(actual, name) {
  const { alt, size, pixel } = assets[name]
  const pixels = Array.from({ length: size[0] * size[1] }, () => pixel).flat()
  assert.deepEqual(actual, { alt, size, pixels }, name + ' decoded image')
}

function assertContent(content, draft) {
  assert.equal(content.heading, 'Read-back evidence', 'semantic heading')
  assert.equal(content.headingSize, '22px', 'computed heading size')
  assert.ok(content.digestWeight >= 700, 'computed digest emphasis')
  assert.deepEqual(content.list, ['Preserve both copies'], 'semantic list')
  assert.equal(content.code, 'const draft = "saved"', 'semantic code block')
  assertImage(content.cover, 'cover')
  assert.ok(content.coverBeforeBody, 'cover above body')
  assert.equal(content.figures.length, draft.figures.length, 'figure count')
  for (const [index, name] of draft.figures.entries()) {
    const figure = content.figures[index]
    assert.equal(figure.caption, assets[name].caption, name + ' caption')
    assertImage(figure.image, name)
    assert.ok(figure.captionBelowImage, name + ' caption below the image')
    if (index > 0) assert.ok(figure.top > content.figures[index - 1].top, 'figures appear in order')
  }
}

async function saveEditor(page, outcome) {
  await page.getByRole('button', { name: 'Save Draft', exact: true }).click()
  await page.waitForFunction(expected => document.querySelector('[aria-label="Save outcome"]').value === expected, outcome)
  const id = await page.getByLabel('Saved draft ID').textContent()
  if (outcome === 'Unknown') {
    assert.equal(id, '')
    assert.equal(await page.getByRole('button', { name: 'Save Draft', exact: true }).isDisabled(), true)
  } else {
    assert.match(id, /^synthetic-wechat-draft-[0-9a-f-]+$/)
  }
  return id
}

async function findDraftByEditorKey(page, key) {
  const matches = page.getByRole('list', { name: 'Drafts' }).locator(`[data-editor-key="${key}"] a`)
  const ids = await matches.allTextContents()
  assert.ok(ids.length <= 1, 'duplicate Draft Box rows for ' + key)
  return ids[0]
}

async function verifyReadback(page, id, draft, expectedText) {
  const link = page.getByRole('link', { name: id, exact: true })
  assert.equal(await link.count(), 1, 'Draft Box contains the exact saved ID')
  await link.click()
  await page.waitForURL(draftUrl(id))
  const saved = page.getByRole('article', { name: 'Saved draft' })
  assert.equal(await saved.locator('#draft-id').textContent(), id, 'read-back draft ID')
  assert.equal(await saved.locator('#digest').textContent(), draft.digest, 'read-back package digest')
  assert.equal(await saved.getByRole('heading', { level: 1 }).textContent(), draft.title, 'read-back title')
  assert.equal(await saved.locator('#summary').textContent(), draft.summary, 'read-back summary')
  const content = await inspectContent(saved.locator('#body'))
  assert.equal(content.text, expectedText, 'read-back body text')
  assertContent(content, draft)
  return page.url()
}

export async function verifyWechatDraft(browser, bundle, { api, command, experimentId }) {
  const { attempt_id, proposal_version: version, package_digest, manifest, article_html, supervised_draft } = bundle
  const scope = { attempt_id, version, package_digest, evidence_kind: 'synthetic' }
  const prepare = (overwrite_check, status) => command({
    type: 'prepare_draft', ...scope, overwrite_check,
    evidence: 'SYNTHETIC editor inspection before Save Draft.',
  }, status)
  const assertState = async (state, unresolved_unknown = false) => {
    const { items: [item] } = await api(`/api/publish/status?attempt=${attempt_id}`)
    assert.equal(item.attempt_id, attempt_id)
    assert.equal(item.package_digest, package_digest)
    assert.equal(item.state, state)
    assert.equal(item.unresolved_unknown, unresolved_unknown)
    assert.equal(item.public_url, null)
    return item
  }
  const markUnknown = async (scenario, id) => {
    await command({ type: 'unknown_draft', ...scope, reason: `SYNTHETIC Draft Box: ${scenario}.` })
    const { event_count } = await assertState('unknown', true)
    await prepare('empty', 409)
    await command({
      type: 'verify_draft', ...scope, draft_id: id || 'synthetic-unconfirmed-draft', readback_digest: package_digest,
    }, 409)
    assert.equal((await assertState('unknown', true)).event_count, event_count)
  }
  const reconcile = async evidence => {
    await command({
      type: 'reconcile_draft', attempt_id, evidence_kind: scope.evidence_kind,
      note: 'SYNTHETIC operator reconciled the isolated editor state.',
      readback_evidence: evidence,
    })
    await assertState('reconciled')
  }

  assert.equal(supervised_draft.package_digest, package_digest)
  assert.equal(supervised_draft.expected_title, manifest.title)
  assert.equal(supervised_draft.auto_submit, false)
  assert.equal(supervised_draft.confirmed_public_requires_operator, true)
  const target = {
    key: 'synthetic-target-' + randomUUID(), title: manifest.title, summary: manifest.summary,
    html: article_html, digest: package_digest, figures: ['first', 'second'],
  }
  const otherHtml = article_html.replace('Reopen the draft and compare the', 'In the other draft, compare the')
  assert.notEqual(otherHtml, article_html, 'second fixture has different text')
  const other = {
    key: 'synthetic-other-' + randomUUID(), title: 'SYNTHETIC · Other saved draft', summary: 'Another synthetic draft.',
    html: otherHtml, digest: createHash('sha256').update(otherHtml).digest('hex'), figures: ['second', 'first'],
  }
  const controls = new Map([
    ['changed saved title', /^read-back title/],
    ['changed saved body', /^read-back body text/],
    ['different saved draft ID', /^read-back draft ID/],
    ['missing saved draft ID', /^read-back draft ID/],
    ['different saved package digest', /^read-back package digest/],
    ['lost heading style', /^computed heading size/],
    ['swapped figure images', /^first decoded image/],
    ['missing figure image', /^first decoded image/],
  ])
  for (const scenario of [
    'populated conflict', 'no save', 'save acknowledged without persistence', ...controls.keys(),
    'duplicate save', 'lost response after commit', 'lost response without commit', 'matching saved draft',
  ]) {
    // All scenarios share one Kirzner attempt. A stale prepare would silently deduplicate.
    if (scenario !== 'populated conflict') await assertState('reconciled')
    const box = createDraftBox(browser, target.key, scenario)
    const ambiguous = scenario.startsWith('lost response')
    const withOther = ambiguous || scenario === 'matching saved draft'
    const rowCount = page => page.getByRole('list', { name: 'Drafts' }).getByRole('listitem').count()
    const inDraftBox = run => box.inFreshContext(async page => {
      await page.goto(draftBoxUrl)
      return run(page)
    })
    const inEditor = (draft, run) => box.inFreshContext(async page => {
      await page.goto(editorUrl(draft.key))
      return run(page)
    }, { clipboard: true })

    const targetResult = await inEditor(target, async page => {
      const title = page.getByRole('textbox', { name: 'Title' })
      const body = page.getByRole('textbox', { name: 'Body' })
      if (scenario === 'populated conflict') {
        await prepare('populated_conflict', 409)
        assert.equal(await title.inputValue(), 'SYNTHETIC existing draft')
        assert.equal(await body.innerText(), 'SYNTHETIC existing draft')
        return {}
      }
      assert.equal(await title.inputValue(), '')
      assert.equal(await body.innerText(), '')
      const text = await fillEditor(page, target)
      await prepare('empty')
      await assertState('prepared_in_editor')
      assert.equal(await page.getByLabel('Saved draft ID').textContent(), '')
      if (scenario === 'no save') return { text }
      const id = await saveEditor(page, ambiguous ? 'Unknown' : 'Acknowledged')
      if (ambiguous) await markUnknown(scenario, id)
      if (scenario === 'duplicate save') {
        const duplicateId = await saveEditor(page, 'Acknowledged')
        assert.notEqual(duplicateId, id)
      }
      return { id, text }
    })

    if (scenario === 'duplicate save') {
      assert.deepEqual(box.saves, [target.key, target.key])
      await inDraftBox(async page => {
        assert.equal(await rowCount(page), 2)
        await assert.rejects(() => findDraftByEditorKey(page, target.key), { message: /^duplicate Draft Box rows/ })
      })
      await markUnknown(scenario, targetResult.id)
      await reconcile('SYNTHETIC operator confirmed two conflicting rows and discarded this isolated Draft Box.')
      assert.deepEqual(box.saves, [target.key, target.key], 'duplicate reconciliation must not save again')
      continue
    }

    const otherResult = withOther && await inEditor(other, async page => {
      const text = await fillEditor(page, other)
      return { id: await saveEditor(page, 'Acknowledged'), text }
    })
    const targetSaved = !['populated conflict', 'no save'].includes(scenario)
    const initialSaves = [...(targetSaved ? [target.key] : []), ...(withOther ? [other.key] : [])]
    const persisted = targetSaved && !['save acknowledged without persistence', 'lost response without commit'].includes(scenario)
    const expectedRows = Number(persisted) + Number(withOther)
    const readback = await inDraftBox(async page => {
      assert.equal(await rowCount(page), expectedRows)
      const id = await findDraftByEditorKey(page, target.key)
      if (!persisted) {
        assert.equal(id, undefined)
        if (!withOther) assert.equal(await page.getByText('No saved draft', { exact: true }).isVisible(), true)
        return {}
      }
      assert.ok(id, 'exact editor identity has a saved row')
      if (!ambiguous) assert.equal(id, targetResult.id, 'Draft Box ID agrees with Save Draft receipt')
      if (controls.has(scenario)) {
        await assert.rejects(() => verifyReadback(page, id, target, targetResult.text), { message: controls.get(scenario) })
        return { id }
      }
      return { id, url: await verifyReadback(page, id, target, targetResult.text) }
    })
    assert.deepEqual(box.saves, initialSaves, 'no automatic Save Draft retry')

    if (withOther) {
      await inDraftBox(async page => {
        assert.equal(await findDraftByEditorKey(page, other.key), otherResult.id)
        assert.notEqual(readback.id, otherResult.id)
        await verifyReadback(page, otherResult.id, other, otherResult.text)
      })
    }

    if (ambiguous) {
      await assertState('unknown', true)
      await reconcile(readback.id
        ? `SYNTHETIC fresh Draft Box lookup found ${target.key} at ${readback.id} with matching content.`
        : `SYNTHETIC fresh Draft Box lookup found no row for ${target.key}.`)
      await inDraftBox(async page => {
        assert.equal(await rowCount(page), expectedRows, 'reconciliation cannot save a draft')
        assert.equal(await findDraftByEditorKey(page, target.key), readback.id)
      })
      assert.deepEqual(box.saves, initialSaves, 'reconciliation does not automatically retry')
      if (!readback.id) {
        const retry = await inEditor(target, async page => {
          const text = await fillEditor(page, target)
          await prepare('empty')
          await assertState('prepared_in_editor')
          return { id: await saveEditor(page, 'Acknowledged'), text }
        })
        // Simulate losing the editor after retry, before independent read-back.
        await markUnknown('retry awaiting Draft Box read-back', retry.id)
        await inDraftBox(async page => {
          assert.equal(await rowCount(page), expectedRows + 1, 'explicit retry creates exactly one draft')
          assert.equal(await findDraftByEditorKey(page, target.key), retry.id)
          await verifyReadback(page, retry.id, target, retry.text)
        })
        await inDraftBox(async page => {
          assert.equal(await findDraftByEditorKey(page, other.key), otherResult.id)
          await verifyReadback(page, otherResult.id, other, otherResult.text)
        })
        await reconcile(`SYNTHETIC retry reopened at ${retry.id} with matching content and the other draft intact.`)
        assert.deepEqual(box.saves, [...initialSaves, target.key])
      }
    } else if (scenario === 'matching saved draft') {
      const verified = await command({
        type: 'verify_draft', ...scope, draft_id: readback.id, draft_url: readback.url, readback_digest: package_digest,
        note: 'SYNTHETIC operator saved and matched the reopened draft ID, title, summary, styled content, assets, and package SHA-256.',
      })
      assert.equal((await assertState('verified_draft')).draft_id, readback.id)
      assert.deepEqual(verified.experiments.find(item => item.id === experimentId).actions, [])
      console.log('SYNTHETIC WeChat OA: exact Draft Box read-back, image integrity, duplicate detection, and ambiguous save reconciliation verified')
      return readback
    } else {
      await markUnknown(scenario, targetResult.id)
      await reconcile(`SYNTHETIC read-back reviewed: ${scenario}.`)
    }
  }
}
