import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { createServer as createModelServer } from 'node:http'
import { before, after, test } from 'node:test'
import { createRequire } from 'node:module'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { createServer } = await import(pathToFileURL(require.resolve('vite')).href)
let server, browser, origin
before(async () => {
  server = await createServer({ mode: 'package-lab', server: { host: '127.0.0.1', port: 0, strictPort: false, hmr: false } })
  await server.listen()
  origin = 'http://127.0.0.1:' + server.httpServer.address().port
  browser = await chromium.launch({ channel: 'msedge' })
})
after(async () => {
  try { await browser?.close() } finally { await server?.close() }
})

test('verified Models package installs from dev catalog, preserves data on failed and valid updates, and removes only its own data', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  await page.route('https://raw.githubusercontent.com/**', route => route.abort())
  const nav = page.getByRole('navigation', { name: 'Разделы настроек' })
  const models = nav.getByRole('button', { name: 'Модели', exact: true })
  const plugins = nav.getByRole('button', { name: 'Плагины', exact: true })
  const catalog = page.getByRole('region', { name: 'Каталог плагинов' })
  const installed = page.getByRole('region', { name: 'Подключённые плагины' })
  const row = installed.locator('.plugin-row').filter({ hasText: 'Модели' })
  await page.goto(origin)
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  await plugins.click()
  assert.equal(await models.count(), 0)
  await catalog.locator('.plugin-row').filter({ has: page.getByText('Модели', { exact: true }) }).getByRole('button', { name: 'Подключить', exact: true }).click()
  await models.click()
  await page.getByRole('heading', { name: 'Локальная модель' }).waitFor()
  let replies = 0
  const modelServer = createModelServer((req, res) => {
    res.setHeader('content-type', 'application/json')
    if (req.url === '/v1/models') return res.end('{"data":[{"id":"test-model"}]}')
    if (req.url !== '/v1/chat/completions') return res.writeHead(404).end('{}')
    if (++replies === 1) return res.writeHead(502).end('{}')
    res.end('{"choices":[{"message":{"content":"Готово"}}]}')
  })
  t.after(() => new Promise(resolve => modelServer.close(resolve)))
  await new Promise(resolve => modelServer.listen(0, '127.0.0.1', resolve))
  const address = 'http://127.0.0.1:' + modelServer.address().port
  const serverField = page.getByRole('textbox', { name: 'Адрес сервера' })
  await serverField.fill(address)
  await serverField.press('Tab')
  await page.getByRole('button', { name: 'Найти модели' }).click()
  const probe = page.getByRole('button', { name: 'Проверить ответ' })
  await probe.click()
  await page.getByRole('alert').filter({ hasText: /502/ }).waitFor()
  await probe.click()
  await page.getByText('Модель ответила: Готово').waitFor()
  assert.equal(replies, 2)
  await page.evaluate(() => localStorage.setItem('my-simple-ai.plugins.memory.v1', 'unrelated'))
  await plugins.click()
  const descriptor = JSON.stringify({ apiVersion: 1, id: 'models', version: '0.2.0',
    settingsTab: { label: 'Модели', description: 'Проверочный пакет' }, capabilities: ['models.local'] })
  const sha256 = createHash('sha256').update(descriptor).digest('hex')
  let corrupt = true
  await page.route('**/__msa-dev/plugin-packages/catalog.json', route => route.fulfill({
    json: { schemaVersion: 2, plugins: [{ id: 'models', version: '0.2.0', sha256 }] },
  }))
  await page.route('**/__msa-dev/plugin-packages/models/0.2.0.json', route =>
    route.fulfill({ body: descriptor + (corrupt ? ' ' : '') }))
  await page.getByRole('button', { name: 'Проверить обновления плагинов' }).click()
  const update = row.getByRole('button', { name: 'Обновить до 0.2.0' })
  await update.click()
  await page.getByRole('alert').filter({ hasText: /целостность/ }).waitFor()
  assert.match(await row.textContent(), /0\.1\.0/)
  corrupt = false
  await update.click()
  await row.getByText('0.2.0', { exact: true }).waitFor()
  await models.click()
  await page.getByRole('heading', { name: 'Локальная модель' }).waitFor()
  assert.equal(await serverField.inputValue(), address + '/v1')
  await plugins.click()
  await row.getByRole('button', { name: 'Отключить', exact: true }).click()
  assert.equal(await models.count(), 0)
  await page.route('**/__msa-dev/plugin-packages/**', route => route.abort('internetdisconnected'))
  await page.reload()
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  await plugins.click()
  await page.getByRole('button', { name: 'Подключить снова', exact: true }).click()
  await models.click()
  await page.getByRole('heading', { name: 'Локальная модель' }).waitFor()
  assert.equal(await serverField.inputValue(), address + '/v1')
  await plugins.click()
  await row.getByRole('button', { name: 'Удалить полностью', exact: true }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByRole('button', { name: 'Отмена', exact: true }).click()
  assert.equal(await models.count(), 1)
  await row.getByRole('button', { name: 'Удалить полностью', exact: true }).click()
  await dialog.getByRole('button', { name: 'Удалить', exact: true }).click()
  await models.waitFor({ state: 'detached' })
  assert.deepEqual(await page.evaluate(() => [
    localStorage.getItem('my-simple-ai.models-preview.v1'), localStorage.getItem('my-simple-ai.plugins.memory.v1'), localStorage.getItem('my-simple-ai.plugins.models.package.v1'),
  ]), [null, 'unrelated', null])
  assert.deepEqual(errors, [])
})
