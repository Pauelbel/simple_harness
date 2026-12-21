import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { after, before, test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

let server, browser
before(async () => {
  server = await preview({ preview: { host: '127.0.0.1', port: 0 } })
  browser = await chromium.launch(process.env.HARNESS_CHROMIUM
    ? { executablePath: process.env.HARNESS_CHROMIUM } : { channel: 'msedge' })
})
after(async () => {
  try { await browser?.close() } finally { await server?.close() }
})

async function openPage(theme) {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  page.setDefaultTimeout(5000)
  await page.addInitScript(theme => {
    localStorage.setItem('my-simple-ai.theme', theme)
    localStorage.setItem('simple-harness.model.v1', JSON.stringify({ server: 'http://127.0.0.1:11434', model: 'model'.repeat(24) }))
  }, theme)
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = name => page.getByRole('button', { name, exact: true })
  await button('Настройки').waitFor()
  return { page, button, content: page.locator('.settings-content') }
}

async function checkWidth(panel, name) {
  assert.ok(await panel.evaluate(el => el.scrollWidth <= el.clientWidth + 1), name)
}

test('settings and memory tabs fit the minimum window in both themes', async () => {
  for (const theme of ['dark', 'light']) {
    const { page, button, content } = await openPage(theme)
    await button('Настройки').click()
    const fonts = page.getByRole('combobox', {name:'Шрифт интерфейса'})
    for (const font of await fonts.locator('option').evaluateAll(options => options.map(o=>o.value))) {
      await fonts.selectOption(font)
      await checkWidth(page.getByRole('navigation', {name:'Разделы приложения'}), theme + ' ' + font)
    }
    await fonts.selectOption('system')
    const tabs = page.getByRole('navigation', { name: 'Разделы настроек' })
    for (const name of ['Общие', 'Модели', 'Заметки']) {
      await tabs.getByRole('button', { name }).click()
      await checkWidth(content, theme + ' ' + name)
    }

    await button('Память').click()
    for (const tab of ['Память сеанса', 'Общая память', 'Папка памяти']) {
      await button(tab).click()
      await checkWidth(content, theme + ' ' + tab)
    }
    await page.close()
  }
})
