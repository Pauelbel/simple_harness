// Opt-in Windows smoke. Uses a new app identifier, test-only key and temporary notes.
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto'
import { readFile, mkdir, mkdtemp, writeFile, access } from 'node:fs/promises'
import { createServer } from 'node:http'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

if (process.platform !== 'win32') throw Error('This smoke needs Windows/WebView2.')
const root = fileURLToPath(new URL('../', import.meta.url))
const apps = join(root, 'apps')
const require = createRequire(join(apps, 'package.json'))
const { chromium } = require('playwright-core')
const target = join(apps, 'src-tauri', 'target', 'models-rc')
const dist = join(target, 'frontend')
const nonce = randomBytes(6).toString('hex')
const identifier = 'ai.mysimple.desktop.models-rc-' + nonce
const prefs = join(process.env.APPDATA, identifier)
const local = join(process.env.LOCALAPPDATA, identifier)
const notes = await mkdtemp(join(tmpdir(), 'msa-rc-notes-'))
const state = join(local, 'plugins', 'models.package.json')
const { publicKey, privateKey } = generateKeyPairSync('ed25519')
const key = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url').toString('base64')
const config = {
  identifier,
  build: { frontendDist: './target/models-rc/frontend' },
  app: { windows: [{ label: 'main', title: 'Simple Harness Models Candidate', visible: false, width: 900, height: 600, minWidth: 900, minHeight: 600 }] },
}
function build(binary, args, extra) {
  const result = spawnSync(binary, args, { cwd: apps, env: { ...process.env, ...extra }, windowsHide: true, stdio: 'inherit' })
  if (result.status !== 0) throw result.error ?? new Error(binary + ' exited: ' + result.status)
}
build(process.execPath, [join(apps, 'node_modules', 'vite', 'bin', 'vite.js'), 'build', '--outDir', dist, '--emptyOutDir', '--logLevel', 'warn'], {
  VITE_MSA_MODELS_HOST: 'candidate',
})
build('cargo.exe', ['build', '--manifest-path', 'src-tauri/Cargo.toml', '--offline', '--locked',
  '--target', 'x86_64-pc-windows-gnu', '--bin', 'my-simple-ai', '--features', 'models-candidate,tauri/custom-protocol', '-j', '10'], {
  CARGO_TARGET_DIR: target, TAURI_CONFIG: JSON.stringify(config), MSA_MODELS_CATALOG_PUBLIC_KEY: key,
})
await mkdir(prefs, { recursive: true })
await writeFile(join(prefs, 'notes-root.json'), JSON.stringify(notes))
const listen = server => new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
const close = server => new Promise(resolve => server.close(resolve))
const reservation = createServer()
await listen(reservation)
const debuggerPort = reservation.address().port
await close(reservation)

let requests = 0
const models = createServer((req, res) => {
  requests++
  res.setHeader('content-type', 'application/json')
  if (req.url === '/v1/models') return res.end('{"data":[{"id":"fixture"}]}')
  if (req.url === '/v1/chat/completions') return res.end('{"choices":[{"message":{"content":"Готово"}}]}')
  return res.writeHead(404).end('{}')
})
await listen(models)
const server = 'http://127.0.0.1:' + models.address().port
const app = spawn(join(target, 'x86_64-pc-windows-gnu', 'debug', 'my-simple-ai.exe'), [], {
  cwd: apps, windowsHide: true, stdio: 'ignore',
  env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-address=127.0.0.1 --remote-debugging-port=' + debuggerPort },
})
const debug = 'http://127.0.0.1:' + debuggerPort
let browser
try {
  const deadline = Date.now() + 15000
  while (Date.now() < deadline) {
    if (app.exitCode !== null) throw Error('Candidate exited: ' + app.exitCode)
    try { if ((await fetch(debug + '/json/version', { signal: AbortSignal.timeout(700) })).ok) break } catch {}
    await new Promise(resolve => setTimeout(resolve, 200))
  }
  browser = await chromium.connectOverCDP(debug, { timeout: 8000 })
  const context = browser.contexts()[0]
  const page = context.pages()[0] ?? await context.waitForEvent('page', { timeout: 8000 })
  page.setDefaultTimeout(10000)
  const errors = []
  page.on('pageerror', reason => errors.push(reason.message))
  page.on('console', message => { if (message.type() === 'error') errors.push(message.text()) })
  const nav = page.getByRole('navigation', { name: 'Разделы настроек' })
  const openSettings = () => page.getByRole('button', { name: 'Настройки', exact: true }).click()
  const openPlugins = () => nav.getByRole('button', { name: 'Плагины', exact: true }).click()
  const modelTab = nav.getByRole('button', { name: 'Модели', exact: true })
  const invoke = (command, args) => page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args])
  const refusal = /подключите плагин/
  const noModel = async () => {
    await assert.rejects(invoke('plugin_models_request', { action: 'list', server }), refusal)
    assert.equal(await modelTab.count(), 0)
  }
  try {
    await page.waitForURL(url => url.hostname === 'tauri.localhost')
    await page.getByRole('button', { name: 'Новая заметка' }).waitFor()
  } catch (reason) {
    console.error('Candidate start:', page.url(), errors, (await page.locator('body').textContent({ timeout: 1000 }).catch(() => ''))?.slice(0, 400))
    throw reason
  }
  assert.equal(await page.evaluate(() => new URL(location.href).hostname), 'tauri.localhost')
  assert.equal(await invoke('get_notes_root'), notes, 'Refuse to make any changes outside the isolated notes folder.')
  await page.getByRole('button', { name: 'Новая заметка' }).click()
  const input = page.getByRole('textbox', { name: 'Имя заметки' })
  await input.fill('Проверка изоляции')
  await input.press('Enter')
  await page.getByRole('heading', { name: 'Проверка изоляции', level: 2 }).waitFor()
  await openSettings()
  await noModel()

  // Seed the result of a signed installation. Actual public catalog remains unpublished.
  const pkg = await readFile(join(root, 'plugins', 'models', 'plugin.json'))
  const version = JSON.parse(pkg).version
  const sha256 = createHash('sha256').update(pkg).digest('hex')
  const payload = Buffer.from(JSON.stringify({ schemaVersion: 2, plugins: [{ id: 'models', version, sha256 }] }))
  const signature = sign(null, Buffer.concat([Buffer.from('my-simple-ai:plugin-catalog:v2\0'), payload]), privateKey)
  const envelope = Buffer.from(JSON.stringify({ payload: payload.toString('base64'), signature: signature.toString('base64') }))
  await mkdir(join(local, 'plugins'), { recursive: true })
  await writeFile(state, JSON.stringify({ enabled: true, catalog: envelope.toString('base64'), package: pkg.toString('base64') }))
  await page.reload()
  await openSettings()
  await modelTab.click()
  assert.equal(requests, 0)
  const endpoint = page.getByRole('textbox', { name: 'Адрес сервера' })
  await endpoint.fill(server)
  await endpoint.press('Tab')
  await page.getByRole('button', { name: 'Найти модели' }).click()
  await page.getByRole('button', { name: 'Проверить ответ' }).click()
  await page.getByText('Модель ответила: Готово').waitFor()
  assert.equal(requests, 2)
  await openPlugins()
  await page.getByRole('button', { name: 'Отключить', exact: true }).click()
  await modelTab.waitFor({ state: 'detached' })
  await noModel()
  await page.getByRole('button', { name: 'Подключить снова', exact: true }).click()
  await modelTab.click()
  assert.equal(await endpoint.inputValue(), server + '/v1')
  await openPlugins()
  await page.getByRole('button', { name: 'Удалить полностью', exact: true }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Удалить', exact: true }).click()
  await modelTab.waitFor({ state: 'detached' })
  await noModel()
  await assert.rejects(access(state), { code: 'ENOENT' })
  await page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button', { name: 'Заметки', exact: true }).click()
  await page.getByText('Проверка изоляции', { exact: true }).first().waitFor()
  assert.deepEqual(errors, [])
  console.log('Packaged WebView2: isolated notes, signed activation, local model reply, disable/re-enable, removal passed.')
} finally {
  await browser?.close().catch(() => undefined)
  if (app.exitCode === null) app.kill()
  await close(models)
}
