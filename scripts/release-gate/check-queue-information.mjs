import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

const [lightOrigin, darkOrigin, checker, sidecar] = process.argv.slice(2)
const { chromium } = await import(pathToFileURL(join(sidecar, 'node_modules/playwright/index.mjs')).href)
const { runBlockInformation } = await import(pathToFileURL(checker).href)

await runBlockInformation(chromium, [[lightOrigin, 'light'], [darkOrigin, 'dark']].map(([origin, colorScheme]) => ({
  url: new URL('/', origin).href,
  ready: 'dl[aria-label="Decision summary"]',
  viewport: { width: 390, height: 844 },
  colorScheme,
  states: [{
    id: 'no-matching-exceptions',
    selector: 'main .queue-list:has(> p:text-is("No matching exceptions.")), main p:text-is("No matching exceptions."):not(.queue-list p)',
    state: 'empty', maxHeight: 48, fullCard: '.card',
  }],
  metrics: ['Pending Approval', 'Verify Live', 'Blocked', 'Published 7d'].map(label => ({
    key: label + '/publishing-queue',
    selector: `main .kpi:has(> dt:text-is("${label}"))`,
    required: true,
  })),
})))
