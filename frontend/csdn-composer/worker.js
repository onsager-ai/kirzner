import { fill } from './fill.js'
import { destination, host, origin, permission, synthetic } from './target.js'

const reviewUrl = chrome.runtime.getURL('compose.html')
const lifetime = 60_000
const alarmName = 'csdn-editor-access'
let review
// After a worker restart, discard any permission left by a stopped review.
const startup = chrome.permissions.remove(permission)
chrome.runtime.onStartup.addListener(() => void startup.catch(() => {}))

function openReview(tab) {
  if (tab.id === undefined) return
  const params = new URLSearchParams({ tab: tab.id, window: tab.windowId })
  return chrome.windows.create({ type: 'popup', url: reviewUrl + '?' + params })
}
chrome.action.onClicked.addListener(openReview)

function notify(session, state) {
  try {
    session.port.postMessage({ state })
  } catch {
    // The review window was closed.
  }
}

async function finish(session, state) {
  if (review !== session || session.finished) return
  session.finished = true
  try {
    await chrome.permissions.remove(permission)
    await chrome.alarms.clear(alarmName)
  } catch {
    state = 'unknown'
  } finally {
    review = undefined
    notify(session, state)
  }
}

chrome.alarms.onAlarm.addListener(alarm => {
  if (alarm.name !== alarmName) return
  if (review) void finish(review, review.started ? 'unknown' : 'expired')
  else void chrome.permissions.remove(permission)
})
chrome.permissions.onAdded.addListener(({ origins }) => {
  if (origins?.includes(permission.origins[0]) &&
      (!review || review.finished || Date.now() >= review.deadline)) {
    void chrome.permissions.remove(permission)
  }
})
chrome.tabs.onRemoved.addListener(tabId => {
  if (review?.tab === tabId) void finish(review, review.started ? 'unknown' : 'not_filled')
})

function live(session) {
  return review === session && !session.finished && Date.now() < session.deadline
}

async function selectedEditor(session) {
  if (!live(session)) return
  const [tab] = await chrome.tabs.query({ active: true, windowId: session.window })
  if (tab?.id !== session.tab || !tab.url || tab.pendingUrl) return
  const url = new URL(tab.url)
  // Only the reserved fixture origin uses query parameters for test cases.
  if (url.origin !== origin || url.origin + url.pathname !== destination ||
      url.username || url.password || url.hash || (!synthetic && url.search)) return
  return tab.url
}

async function prepare(session) {
  let state = 'not_filled'
  let claim
  try {
    const selected = await selectedEditor(session)
    if (!selected || !await chrome.permissions.contains(permission)) return

    // Take the browser's document ID before the host releases the one-time
    // draft. A reload to the same URL invalidates this injection target.
    const [document] = await chrome.scripting.executeScript({
      target: { tabId: session.tab },
      func: expectedUrl => location.href === expectedUrl,
      args: [selected],
    })
    if (!document?.result || !document.documentId || !live(session)) return

    claim = await chrome.runtime.sendNativeMessage(host, { command: 'claim' })
    if (claim?.state !== 'claimed') {
      state = claim?.state === 'unknown' ? 'unknown' : 'not_filled'
      return
    }
    state = 'unknown'
    const expiresAt = Math.min(session.deadline, claim.expires_at)
    if (claim.destination !== destination || !Number.isSafeInteger(claim.expires_at) ||
        typeof claim.title !== 'string' || typeof claim.body !== 'string') return
    if (await selectedEditor(session) !== selected || !live(session) || Date.now() >= expiresAt) {
      state = 'not_filled'
      return
    }
    const [injection] = await chrome.scripting.executeScript({
      target: { tabId: session.tab, documentIds: [document.documentId] },
      func: fill,
      args: [selected, expiresAt, { title: claim.title, body: claim.body }],
    })
    if (injection?.result === 'prepared' || injection?.result === 'not_filled') {
      state = injection.result
    }
  } catch {
    // A failed native or injection call may have reached its destination.
    state = 'unknown'
  } finally {
    // Revoke access before sending evidence. A missing receipt leaves the
    // native claim in Unknown and blocks another release.
    try {
      if (review === session && !session.finished) await chrome.permissions.remove(permission)
      if (live(session) && claim?.state === 'claimed') {
        const receipt = await chrome.runtime.sendNativeMessage(host, {
          command: 'receipt', grant: claim.grant, outcome: state,
        })
        if (receipt?.state !== state) state = 'unknown'
      }
    } catch {
      state = 'unknown'
    }
    await finish(session, state)
  }
}

chrome.runtime.onConnect.addListener(port => {
  if (port.name !== 'csdn-composer' || port.sender?.id !== chrome.runtime.id ||
      port.sender.origin !== 'chrome-extension://' + chrome.runtime.id ||
      (port.sender.frameId ?? 0) !== 0) return
  const url = new URL(port.sender.url)
  if (url.href.split('?')[0] !== reviewUrl || !url.searchParams.has('tab') ||
      !url.searchParams.has('window')) return
  if (review) {
    notify({ port }, 'busy')
    return
  }

  const session = {
    port, tab: Number(url.searchParams.get('tab')), window: Number(url.searchParams.get('window')),
    deadline: Date.now() + lifetime, started: false, finished: false,
  }
  review = session
  port.onDisconnect.addListener(() => void finish(session, 'expired'))
  port.onMessage.addListener(message => {
    if (!live(session) || !session.ready || session.started) return
    if (message === 'fill') {
      session.started = true
      void prepare(session)
    } else if (message === 'cancel') {
      void finish(session, 'denied')
    }
  })

  void (async () => {
    try {
      await startup
      if (!live(session)) return
      await chrome.alarms.create(alarmName, { when: session.deadline })
      const reply = await chrome.runtime.sendNativeMessage(host, { command: 'status' })
      if (!live(session)) return
      // Production has no trusted approval producer or active-account
      // verifier. Keep the gate closed even if a registered host says ready.
      if (!synthetic || reply?.state !== 'ready') {
        await finish(session, 'blocked')
        return
      }
      session.ready = true
      notify(session, 'ready')
    } catch {
      await finish(session, 'unavailable')
    }
  })()
})
