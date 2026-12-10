import assert from 'node:assert/strict'

const origin = 'https://wechat-draft.fixture.invalid'
const draftId = 'synthetic-wechat_oa-draft'
export const syntheticWechatDraftUrl = `${origin}/draft-box`

// This local editor uses fixture controls and storage. It never loads WeChat.
function editorPage({ package_digest }, scenario) {
  const populated = scenario === 'populated conflict' ? 'SYNTHETIC existing draft' : ''
  return `<label>Title <input id="title" value="${populated}"></label>
    <label>Summary <input id="summary"></label>
    <div id="body" role="textbox" aria-label="Body" contenteditable="true" style="min-height: 2em">${populated}</div>
    <button id="save">Save Draft</button><output id="saved-id" aria-label="Saved draft ID"></output>
    <a href="/draft-box">Draft Box</a>
    <script>
      document.querySelector('#save').addEventListener('click', () => {
        const record = {
          id: ${JSON.stringify(draftId)},
          title: document.querySelector('#title').value,
          summary: document.querySelector('#summary').value,
          body: document.querySelector('#body').innerHTML,
          digest: ${JSON.stringify(package_digest)},
        }
        const saved = { ...record, ...${JSON.stringify({
          'changed saved title': { title: 'SYNTHETIC changed title' },
          'changed saved body': { body: '<p>SYNTHETIC changed body</p>' },
          'different saved draft ID': { id: 'synthetic-other-draft' },
          'different saved package digest': { digest: '0'.repeat(64) },
        }[scenario] ?? {})} }
        if (${JSON.stringify(scenario !== 'save acknowledged without persistence')}) {
          localStorage.setItem('draft', JSON.stringify(saved))
        }
        document.querySelector('#saved-id').value = record.id
      })
    </script>`
}

const draftBoxPage = `<h1>Draft Box</h1><p id="empty">No saved draft</p>
  <article hidden aria-label="Saved draft">
    <h2></h2><p id="summary"></p><div id="body"></div><code id="draft-id"></code><code id="digest"></code>
  </article>
  <script>
    const saved = JSON.parse(localStorage.getItem('draft'))
    if (saved) {
      document.querySelector('h2').textContent = saved.title
      document.querySelector('#summary').textContent = saved.summary
      document.querySelector('#body').innerHTML = saved.body
      document.querySelector('#draft-id').textContent = saved.id
      document.querySelector('#digest').textContent = saved.digest
      document.querySelector('article').hidden = false
      document.querySelector('#empty').hidden = true
    }
  </script>`

export async function verifyWechatDraft(browser, bundle, { api, command, experimentId }) {
  const { attempt_id, proposal_version: version, package_digest, manifest, article_html, supervised_draft } = bundle
  const scope = { attempt_id, version, package_digest, evidence_kind: 'synthetic' }
  const prepare = (overwrite_check, status) => command({
    type: 'prepare_draft', ...scope, overwrite_check,
    evidence: 'SYNTHETIC editor inspection before Save Draft.',
  }, status)
  const assertState = async (state, unresolved_unknown = false) => {
    const { items: [item] } = await api(`/api/publish/status?attempt=${attempt_id}`)
    assert.equal(item.state, state)
    assert.equal(item.unresolved_unknown, unresolved_unknown)
    assert.equal(item.public_url, null)
    return item
  }
  const recordUnknown = async scenario => {
    await command({ type: 'unknown_draft', ...scope, reason: `SYNTHETIC Draft Box: ${scenario}.` })
    await assertState('unknown', true)
    await command({ type: 'verify_draft', ...scope, draft_id: draftId, readback_digest: package_digest }, 409)
    await command({
      type: 'reconcile_draft', attempt_id, evidence_kind: scope.evidence_kind,
      note: 'SYNTHETIC operator reconciled the isolated editor state.',
      readback_evidence: `SYNTHETIC read-back reviewed: ${scenario}.`,
    })
  }

  assert.equal(supervised_draft.package_digest, package_digest)
  assert.equal(supervised_draft.expected_title, manifest.title)
  for (const scenario of [
    'populated conflict', 'no save', 'save acknowledged without persistence', 'changed saved title', 'changed saved body',
    'different saved draft ID', 'different saved package digest', 'matching saved draft',
  ]) {
    const context = await browser.newContext({ serviceWorkers: 'block' })
    try {
      await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin })
      const unexpected = []
      await context.route('**/*', route => {
        const url = route.request().url()
        if (route.request().method() === 'GET' && [origin + '/editor', origin + '/draft-box'].includes(url)) {
          const body = url.endsWith('/editor') ? editorPage(bundle, scenario) : draftBoxPage
          return route.fulfill({ contentType: 'text/html; charset=utf-8', body: `<!doctype html><link rel="icon" href="data:,">${body}` })
        }
        unexpected.push(url)
        return route.abort()
      })
      const page = await context.newPage()
      await page.goto(origin + '/editor')
      const title = page.getByRole('textbox', { name: 'Title' })
      const summary = page.getByRole('textbox', { name: 'Summary' })
      const body = page.getByRole('textbox', { name: 'Body' })
      if (scenario === 'populated conflict') {
        await prepare('populated_conflict', 409)
        assert.equal(await title.inputValue(), 'SYNTHETIC existing draft')
        assert.equal(await body.innerText(), 'SYNTHETIC existing draft')
        await recordUnknown(scenario)
        assert.deepEqual(unexpected, [], 'every synthetic editor request must be fulfilled locally')
        continue
      }

      assert.equal(await title.inputValue(), '')
      assert.equal(await body.innerText(), '')
      await title.fill(manifest.title)
      await summary.fill(manifest.summary)
      const expectedText = await page.evaluate(async html => {
        await navigator.clipboard.write([new ClipboardItem({ 'text/html': new Blob([html], { type: 'text/html' }) })])
        return new DOMParser().parseFromString(html, 'text/html').body.textContent
      }, article_html)
      await body.click()
      await body.press('Control+V')
      const heading = body.locator('h2').filter({ hasText: 'Read-back evidence' })
      assert.equal(await heading.evaluate(element => getComputedStyle(element).fontSize), '22px')
      const normalize = value => value.replace(/\s+/g, ' ').trim()
      assert.equal(normalize(await body.innerText()), normalize(expectedText))
      const preparedBody = await body.innerHTML()
      await prepare('empty')
      await assertState('prepared_in_editor')

      const saveReceipt = page.getByLabel('Saved draft ID')
      assert.equal(await saveReceipt.textContent(), '')
      const operatorSaved = scenario !== 'no save'
      if (operatorSaved) await page.getByRole('button', { name: 'Save Draft', exact: true }).click()
      const savedId = await saveReceipt.textContent()
      assert.equal(savedId, operatorSaved ? draftId : '')
      await page.getByRole('link', { name: 'Draft Box', exact: true }).click()
      await page.waitForURL(syntheticWechatDraftUrl)
      const saved = page.getByRole('article', { name: 'Saved draft' })
      const persisted = await saved.isVisible()
      assert.equal(persisted, operatorSaved && scenario !== 'save acknowledged without persistence')
      if (!persisted) {
        assert.equal(await page.getByText('No saved draft', { exact: true }).isVisible(), true)
        await recordUnknown(scenario)
      } else {
        const readbackId = await saved.locator('#draft-id').textContent()
        const readbackDigest = await saved.locator('#digest').textContent()
        const matches = Boolean(savedId) && readbackId === savedId && readbackDigest === package_digest &&
          await saved.locator(':scope > h2').textContent() === manifest.title &&
          await saved.locator('#summary').textContent() === manifest.summary &&
          await saved.locator('#body').innerHTML() === preparedBody
        assert.equal(matches, scenario === 'matching saved draft', scenario)
        if (matches) {
          const verified = await command({
            type: 'verify_draft', ...scope, draft_id: readbackId, draft_url: page.url(), readback_digest: readbackDigest,
            note: 'SYNTHETIC operator clicked Save Draft and matched the reopened draft ID, title, summary, styled content, and package SHA-256.',
          })
          assert.equal((await assertState('verified_draft')).draft_id, readbackId)
          assert.deepEqual(verified.experiments.find(item => item.id === experimentId).actions, [])
        } else {
          await recordUnknown(scenario)
        }
      }
      assert.deepEqual(unexpected, [], 'every synthetic editor request must be fulfilled locally')
    } finally {
      await context.close()
    }
  }
  console.log('SYNTHETIC WeChat OA: rich paste, explicit Save Draft, Draft Box read-back, conflict and reconciliation verified')
}
