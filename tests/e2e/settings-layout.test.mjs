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
    const chat = { id: 'chat', botId: 'bot', draft: '', images: [], skill: 'auto', messages: [] }
    const bot = { id: 'bot', name: 'QA', title: 'Руководитель QA', description: 'QA', memoryEnabled: true }
    localStorage.setItem('my-simple-ai.theme', theme)
    localStorage.setItem('simple-harness.dialogues.v2', JSON.stringify({ current: 'chat', chats: [chat], bots: [bot] }))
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

async function expand(summary) {
  await summary.press('Enter')
  assert.ok(await summary.evaluate(el => {
    const panel = el.closest('details')
    return panel.open && parseFloat(getComputedStyle(panel).borderTopWidth) > 0
  }), await summary.textContent())
}

test('settings and expanded bot panels fit the minimum window in both themes', async () => {
  for (const theme of ['dark', 'light']) {
    const { page, button, content } = await openPage(theme)
    await button('Настройки').click()
    const tabs = page.getByRole('navigation', { name: 'Разделы настроек' })
    for (const name of ['Общие', 'Модели', 'Заметки']) {
      await tabs.getByRole('button', { name }).click()
      await checkWidth(content, theme + ' ' + name)
    }

    await button('Память').click()
    await content.getByRole('switch', { name: 'Запоминать между чатами' }).waitFor()
    await checkWidth(content, theme + ' Память')
    await page.evaluate(() => {
      window.isTauri = true
      window.__TAURI_INTERNALS__ = { invoke: async cmd => {
        if (cmd === 'chat_file_policy') return { roots: [], ask: true }
        throw Error('Unexpected command: ' + cmd)
      } }
    })
    await button('Чат').click()
    await button('Боты').click()
    await button('Настройки бота: Руководитель QA').click()
    const editor = page.getByRole('dialog', { name: 'Настройки бота' })
    await expand(editor.getByText('Дополнительные настройки', { exact: true }))
    await expand(editor.getByText('Порог и лимиты сжатия', { exact: true }))
    await expand(editor.getByText('Файлы и разрешения', { exact: true }))
    await editor.getByLabel('Резерв ответа').waitFor()
    await checkWidth(editor, theme + ' Настройки бота')
    await page.close()
  }
})
