import { destination, permission, synthetic } from './target.js'

const status = document.querySelector('#status')
const fillButton = document.querySelector('#fill')
if (synthetic) {
  document.querySelector('#heading').textContent = 'Synthetic CSDN composer'
  document.querySelector('#manual-editor').href = destination
}

const messages = {
  ready: 'Review the selected editor before filling.',
  blocked: 'Automatic fill is unavailable. It requires a trusted CSDN fill approval and independent verification of the active CSDN account. Use manual Copy.',
  unavailable: 'The local composer host is unavailable. Use manual Copy.',
  busy: 'Finish the other composer window first.',
  expired: 'The fill window expired. Check the editor before another attempt.',
  denied: 'Editor access was declined. The composer did not fill any fields.',
  not_filled: 'The composer did not fill any fields. Check the selected tab, editor fields and approval.',
  prepared: 'Title and Markdown prepared in the editor. Review them before publishing. Owner edits and what goes live are outside this receipt.',
  unknown: 'The preparation outcome is unknown. Inspect the editor and any saved draft before continuing.',
}

const port = chrome.runtime.connect({ name: 'csdn-composer' })
let terminal = false
port.onMessage.addListener(({ state }) => {
  terminal = state !== 'ready'
  status.textContent = messages[state] ?? messages.unknown
  fillButton.disabled = state !== 'ready'
})
port.onDisconnect.addListener(() => {
  fillButton.disabled = true
  if (!terminal) status.textContent = messages.unknown
})

fillButton.addEventListener('click', async () => {
  fillButton.disabled = true
  status.textContent = 'Checking the selected editor…'
  try {
    const granted = await chrome.permissions.request(permission)
    port.postMessage(granted ? 'fill' : 'cancel')
  } catch {
    // A stopped worker cannot accept a grant from an earlier review window.
    await chrome.permissions.remove(permission)
    status.textContent = messages.expired
  }
})
