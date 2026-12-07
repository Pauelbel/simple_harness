import assert from 'node:assert/strict'
import { createHash, generateKeyPairSync, sign } from 'node:crypto'
import { createRequire } from 'node:module'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { createServer } = await import(pathToFileURL(require.resolve('vite')).href)
const feedUrl = 'https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/heads/master/plugins/catalog-v2.signed.json'
const releaseUrl = 'https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/tags/plugin-models-v0.1.0/plugins/models/plugin.json'
const { publicKey, privateKey } = generateKeyPairSync('ed25519')
const wrong = generateKeyPairSync('ed25519').privateKey
const descriptor = JSON.stringify({ apiVersion: 1, id: 'models', version: '0.1.0',
  settingsTab: { label: 'Модели', description: 'Пакет из релиза' }, capabilities: ['models.local'] })
const feed = Buffer.from(JSON.stringify({ schemaVersion: 2, plugins: [{ id: 'models', version: '0.1.0',
  sha256: createHash('sha256').update(descriptor).digest('hex') }] }))
const signFeed = (key = privateKey) => sign(null, Buffer.concat([
  Buffer.from('my-simple-ai:plugin-catalog:v2\0'), feed,
]), key).toString('base64')

test('GitHub mode ignores untrusted catalogs and installs only from the verified release URL', async t => {
  const keys = publicKey.export({ format: 'jwk' })
  const vite = await createServer({ mode: 'package-lab',
    server: { host: '127.0.0.1', port: 0, strictPort: false, hmr: false },
    define: {
      'import.meta.env.VITE_MSA_PLUGIN_SOURCE': JSON.stringify('github'),
      'import.meta.env.VITE_MSA_PLUGIN_PUBLIC_KEY': JSON.stringify(Buffer.from(keys.x, 'base64url').toString('base64')),
    },
  })
  t.after(() => vite.close())
  await vite.listen()
  const origin = 'http://127.0.0.1:' + vite.httpServer.address().port
  const browser = await chromium.launch({ channel: 'msedge' })
  t.after(() => browser.close())
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  page.setDefaultTimeout(8000)
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  await page.addInitScript(() => {
    localStorage.setItem('my-simple-ai.plugins.models.package.v1', JSON.stringify([{
      manifest: { schemaVersion: 1, id: 'models', label: 'Локальные модели', description: 'Локальный пакет',
        setting: { label: 'Включено', default: true } }, installed: true, value: true, version: '0.1.0',
    }]))
  })
  let signature = signFeed(wrong)
  let mode = 'redirect'
  let requests = 0
  let redirects = 0
  let localFallback = 0
  const headers = { 'access-control-allow-origin': '*', 'content-type': 'application/json' }
  await page.route('**/__msa-dev/plugin-packages/**', route => { localFallback++; return route.abort() })
  await page.route('https://raw.githubusercontent.com/**', route => {
    const url = route.request().url()
    if (url === feedUrl) return route.fulfill({ json: { payload: feed.toString('base64'), signature }, headers })
    if (url === releaseUrl) {
      requests++
      if (mode === 'redirect') return route.fulfill({ status: 302, headers: { ...headers, location: releaseUrl + '?other=1' } })
      return route.fulfill({ body: descriptor + (mode === 'corrupt' ? ' ' : ''), headers })
    }
    if (url === releaseUrl + '?other=1') redirects++
    return route.abort()
  })
  const nav = page.getByRole('navigation', { name: 'Разделы настроек' })
  const models = nav.getByRole('button', { name: 'Модели', exact: true })
  const plugins = nav.getByRole('button', { name: 'Плагины', exact: true })
  const offer = page.getByRole('region', { name: 'Каталог плагинов' }).locator('.plugin-row')
    .filter({ has: page.getByText('Модели', { exact: true }) }).getByRole('button', { name: 'Подключить', exact: true })
  await page.goto(origin)
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  await plugins.click()
  await page.getByRole('status').filter({ hasText: /подпись каталога/i }).waitFor()
  assert.equal(await offer.count(), 0)
  assert.equal(await nav.getByText('Локальные модели', { exact: true }).count(), 0)
  assert.equal(requests, 0)
  signature = signFeed()
  await page.getByRole('button', { name: 'Проверить обновления плагинов' }).click()
  assert.equal(requests, 0)
  await offer.click()
  await page.getByRole('alert').filter({ hasText: /Не удалось скачать пакет/ }).waitFor()
  assert.equal(redirects, 0)
  assert.equal(await models.count(), 0)
  mode = 'corrupt'
  await offer.click()
  await page.getByRole('alert').filter({ hasText: /целостность/ }).waitFor()
  assert.equal(await models.count(), 0)
  mode = 'ok'
  await offer.click()
  await models.click()
  await page.getByRole('heading', { name: 'Локальная модель' }).waitFor()
  assert.equal(requests, 3)
  signature = signFeed(wrong)
  await plugins.click()
  await page.getByRole('button', { name: 'Проверить обновления плагинов' }).click()
  await page.getByRole('status').filter({ hasText: /подпись каталога/i }).waitFor()
  await page.reload()
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  await models.click()
  await page.getByRole('heading', { name: 'Локальная модель' }).waitFor()
  await page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button', { name: 'Заметки' }).click()
  await page.getByRole('button', { name: 'Новая заметка' }).waitFor()
  assert.equal(localFallback, 0)
  assert.deepEqual(errors, [])
})
