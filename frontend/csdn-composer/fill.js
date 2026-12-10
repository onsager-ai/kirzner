// Serialized by chrome.scripting and executed in its isolated world.
export function fill(expectedUrl, expiresAt, draft) {
  if (location.href !== expectedUrl || Date.now() >= expiresAt) return 'not_filled'
  if (!draft.title.trim() || !draft.body.trim() || /[\r\n]/.test(draft.title) ||
      draft.body.includes('\r')) return 'not_filled'
  const titles = document.querySelectorAll('input.article-bar__title')
  const bodies = document.querySelectorAll('textarea.editor__markdown')
  if (titles.length !== 1 || bodies.length !== 1) return 'not_filled'
  const [title] = titles
  const [body] = bodies
  const editable = field => !field.matches(':disabled, [readonly]') &&
    field.checkVisibility({ opacityProperty: true, visibilityProperty: true })
  if (title.type !== 'text' || !editable(title) || !editable(body)) return 'not_filled'
  if ((title.value !== '' && title.value !== draft.title) ||
      (body.value !== '' && body.value !== draft.body)) return 'not_filled'

  const fields = [
    [title, draft.title, HTMLInputElement.prototype],
    [body, draft.body, HTMLTextAreaElement.prototype],
  ]
  let wrote = false
  for (const [field, value, prototype] of fields) {
    if (location.href !== expectedUrl || Date.now() >= expiresAt || !field.isConnected ||
        !editable(field) || (field.value !== '' && field.value !== value)) {
      return wrote ? 'unknown' : 'not_filled'
    }
    if (field.value === value) continue
    wrote = true
    Object.getOwnPropertyDescriptor(prototype, 'value').set.call(field, value)
    field.dispatchEvent(new Event('input', { bubbles: true }))
  }
  return location.href === expectedUrl && title.isConnected && body.isConnected &&
    title.value === draft.title && body.value === draft.body ? 'prepared' : 'unknown'
}
