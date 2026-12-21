// Windows/WebView2 smoke, fresh application identity and temporary notes per invocation.
// Run with the portable GNU Rust environment. --live tests the catalog install buttons.
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises'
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
const lifecycle = process.argv.includes('--lifecycle')
const live = process.argv.includes('--live')
const upgrade = process.argv.includes('--upgrade')
const staged = process.argv.includes('--staged')
assert.ok(!staged || (!live && !upgrade), 'Staged receipts are a separate offline verification mode.')
const audit = process.env.MSA_IMPECCABLE
let debugPort
const id = 'ai.mysimple.desktop.release-check-' + randomBytes(8).toString('hex')
const target = join(apps, 'src-tauri', 'target', 'models-rc')
const dist = join(target, 'release-ui')
const notes = await mkdtemp(join(tmpdir(), 'msa-package-notes-'))
const prefs = join(process.env.APPDATA, id)
const cfg = {
  identifier: id, build: { frontendDist: './target/models-rc/release-ui' },
  app: { windows: [{ label: 'main', title: 'Simple Harness plugin verification', visible: !!audit, width: 900, height: 600, minWidth: 900, minHeight: 600 }] }
}
function build(bin, args, extra) {
  const result = spawnSync(bin, args, { cwd: apps, windowsHide: true, stdio: 'inherit', env: { ...process.env, ...extra } })
  if (result.status !== 0) throw result.error ?? Error('Build failed: ' + bin)
}
build(process.execPath, [join(apps, 'node_modules/vite/bin/vite.js'), 'build', '--mode', lifecycle ? 'production' : 'package-lab', '--outDir', dist, '--emptyOutDir', '--logLevel', 'warn'], { VITE_MSA_MODELS_HOST: '' })
build('cargo.exe', ['build', '--manifest-path', 'src-tauri/Cargo.toml', '--locked', '--offline', '--bin', 'my-simple-ai',
  '--features', 'tauri/custom-protocol', '--target', 'x86_64-pc-windows-gnu'], { CARGO_TARGET_DIR: target, TAURI_CONFIG: JSON.stringify(cfg) })
await mkdir(prefs, { recursive: false })
await writeFile(join(prefs, 'notes-root.json'), JSON.stringify(notes), { flag: 'wx' })
const listen = server => new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
const close = server => new Promise(resolve => server.close(resolve))
const sleep = n => new Promise(resolve => setTimeout(resolve, n))
const requests = []
const chatBodies = []
const held = new Map()
const fixtureKey = randomBytes(18).toString('hex')
const authorized = []
const model = createServer(async (req, res) => {
  res.setHeader('content-type', 'application/json')
  if (lifecycle) {
    authorized.push(req.headers.authorization === 'Bearer ' + fixtureKey)
    if (req.url.startsWith('/compat/')) {
      if (!authorized.at(-1)) return res.writeHead(401).end('{}')
      req.url = req.url.slice('/compat'.length)
    }
  }
  if (req.url === '/v1/models') return res.end(JSON.stringify({ data: [{ id: 'smoke-local' }] }))
  if (req.url !== '/v1/chat/completions') return res.writeHead(404).end('{}')
  let body = ''
  for await (const chunk of req) body += chunk
  const data = JSON.parse(body)
  if (lifecycle) chatBodies.push(data)
  const { messages, stream } = data
  requests.push(messages)
  const prompt = messages.at(-1).content
  if (lifecycle && typeof prompt === 'string' && prompt.startsWith('lifecycle-')) {
    if (stream) {
      res.setHeader('content-type', 'text/event-stream; charset=utf-8')
      res.write('data: {"choices":[{"delta":{"reasoning_content":"Уточняю детали"}}]}\r\n\r\n')
    }
    held.set(prompt, res)
    return
  }
  if (Array.isArray(messages.at(-1)?.content)) return res.end(JSON.stringify({ choices:[{message:{content:'Изображение получено'}}] }))
  const extracting = messages[0]?.content.startsWith('Extract ')
  if (lifecycle && prompt === 'Давай про редактор') {
    return res.end(JSON.stringify({ choices: [{ message: { content: 'Какой редактор предпочитаете?' } }] }))
  }
  if (lifecycle && extracting && JSON.parse(prompt).message === 'Zed' &&
    JSON.parse(prompt).context.at(-1)?.content === 'Какой редактор предпочитаете?') {
    const fact = { target: 'memory', text: 'Редактор кода — Zed', evidence: 'Zed' }
    return res.end(JSON.stringify({ choices: [{ message: { content: JSON.stringify(fact) } }] }))
  }
  if (lifecycle && prompt === 'Меня зовут Павел') {
    return res.end(JSON.stringify({ choices: [{ message: { content: 'Рад знакомству!', reasoning_content: 'Проверка профиля' } }] }))
  }
  res.end(JSON.stringify({ choices: [{ message: { content: extracting ? '{"fact":null}' : 'Готово' } }] }))
})
await listen(model)
const endpoint = 'http://127.0.0.1:' + model.address().port
const executable = join(target, 'x86_64-pc-windows-gnu/debug/my-simple-ai.exe')
const listings = JSON.parse(await readFile(join(root, 'plugins/listings.json'), 'utf8'))
if (staged && !lifecycle) {
  const receipts = join(process.env.LOCALAPPDATA,id,'plugins','packages-v3')
  await mkdir(receipts,{recursive:true})
  const catalog = (await readFile(join(root,'plugins/catalog-desktop.signed.json'))).toString('base64')
  for(const name of Object.keys(listings)){
    const pkg = (await readFile(join(root,'plugins',name,'package.json'))).toString('base64')
    await writeFile(join(receipts,name+'.json'),JSON.stringify({enabled:true,catalog,package:pkg}),{flag:'wx'})
  }
}
if (upgrade) {
  const receipts = join(process.env.LOCALAPPDATA, id, 'plugins', 'packages-v3')
  await mkdir(receipts, {recursive:true})
  const previous = 'plugin-chat-v1.2.0:plugins/'
  function historicalFile(path) {
    const file = spawnSync('git', ['show', previous + path], {cwd:root, windowsHide:true, maxBuffer:4*1024*1024})
    assert.equal(file.status, 0)
    return file.stdout.toString('base64')
  }
  const catalog = historicalFile('catalog-workspaces.signed.json')
  for (const name of [...Object.keys(listings), 'autotests']) {
    const bytes = historicalFile(name + '/package.json')
    await writeFile(join(receipts, name + '.json'), JSON.stringify({enabled:true, catalog, package:bytes}), {flag:'wx'})
  }
}
let app, browser, page
const errors = []
async function start() {
  const reservation = createServer()
  await listen(reservation)
  const port = debugPort = reservation.address().port
  await close(reservation)
  const debug = 'http://127.0.0.1:' + port
  app = spawn(executable, [], {
    cwd: apps, windowsHide: true, stdio: 'ignore', env: {
      ...process.env,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-address=127.0.0.1 --remote-debugging-port=' + port
    }
  })
  const deadline = Date.now() + 20000
  while (Date.now() < deadline) {
    if (app.exitCode !== null) throw Error('App exited: ' + app.exitCode)
    try { browser = await chromium.connectOverCDP(debug, { timeout: 800 }); break } catch { }
    await sleep(200)
  }
  if (!browser) throw Error('Windows app started without a WebView2 debug connection.')
  const context = browser.contexts()[0]
  page = context.pages()[0] ?? await context.waitForEvent('page', { timeout: 10000 })
  page.setDefaultTimeout(15000)
  page.on('pageerror', e => errors.push(e.message))
  page.on('console', msg => { if (msg.type() === 'error') console.error('WebView2:', msg.text()) })
  await page.waitForURL(u => u.hostname === 'tauri.localhost')
  if (lifecycle) await page.getByRole('textbox', { name: 'Сообщение' }).waitFor()
  else await page.getByRole('button', { name: 'Новая заметка' }).waitFor()
  assert.equal(await invoke('get_notes_root'), notes, 'Only the isolated notes directory may be used.')
}
async function stop() {
  if (app && app.exitCode === null && app.signalCode === null) {
    const exited = new Promise(resolve => app.once('exit', resolve))
    if (page && !page.isClosed()) void invoke('close_window', { quit: true }).catch(() => { })
    await Promise.race([exited, sleep(2000)])
    if (app.exitCode === null && app.signalCode === null) app.kill()
    await exited
  }
  await browser?.close().catch(() => { })
  browser = undefined
  app = undefined
}
const invoke = (command, args) => page.evaluate(([command, args]) => Promise.race([
  window.__TAURI_INTERNALS__.invoke(command, args), new Promise((_, reject) => setTimeout(() => reject(Error(command + ' timed out')), 12000)),
]), [command, args])
const tab = name => page.getByRole('navigation', { name: 'Разделы настроек' }).getByRole('button', { name, exact: true })
const button = (where, name) => where.getByRole('button', { name, exact: true })
const settings = () => button(page, 'Настройки').click()
const rail = name => page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button', { name, exact: true })
const manager = async () => { await settings(); await tab('Плагины').click() }
const row = id => page.locator('.plugin-row').filter({ has: page.getByText(listings[id][0], { exact: true }) })
const frame = id => page.frameLocator('iframe[title="' + listings[id][0] + '"]')
async function install(id) {
  await manager()
  if (upgrade && id === 'chat') return
  const version = JSON.parse(await readFile(join(root, 'plugins', id, 'package.json'), 'utf8')).version
  if (upgrade) await row(id).getByText('1.1.0', { exact:true }).waitFor()
  await button(row(id), upgrade ? 'Обновить до ' + version : 'Подключить').click()
  await row(id).getByText(version, { exact:true }).waitFor()
  await tab(listings[id][0]).waitFor()
  const shortcut = rail(listings[id][0])
  await tab(listings[id][0]).locator('svg path').waitFor()
  if (['models', 'memory'].includes(id)) assert.equal(await shortcut.count(), 0)
  else await shortcut.locator('svg path').waitFor()
  console.log(upgrade ? 'Updated' : 'Installed', id, 'from catalog')
}
async function open(id, settingsOnly = false) {
  if (lifecycle) {
    if (id !== 'chat' || !await page.getByRole('textbox', {name:'Сообщение', exact:true}).isVisible()) {
      await rail(listings[id][0]).click()
    }
    return page
  }
  if (settingsOnly || ['models', 'memory'].includes(id)) {
    await settings()
    await tab(listings[id][0]).click()
    const f = frame(id)
    await f.locator('html.plugin-frame').waitFor()
    return f
  }
  const shortcut = rail(listings[id][0])
  await shortcut.click()
  await page.getByRole('heading', { name: listings[id][0], level: 1, exact: true }).waitFor()
  assert.equal(await shortcut.getAttribute('aria-current'), 'page')
  const f = frame(id)
  await f.locator('html.plugin-frame').waitFor()
  return f
}

async function checkInterfaceZoom() {
  const original = await page.evaluate(() => devicePixelRatio)
  const match = scale => page.waitForFunction(expected =>
    Math.abs(devicePixelRatio - expected) < 0.025, original * scale, {timeout:5000})
  await page.getByRole('textbox', { name:'Сообщение' }).press('Control+-')
  await match(0.9)
  await rail('Заметки').click()
  const heading = page.locator('.editor-shell .ProseMirror h1').first()
  await heading.click()
  await page.keyboard.press('Control+-')
  await match(0.8)
  await heading.hover({position:{x:12,y:10}})
  const tools = page.locator('.milkdown-block-handle[data-show=true] .operation-item')
  await tools.first().waitFor({timeout:5000})
  assert.equal(await tools.count(),2)
  assert.ok(await tools.evaluateAll(items => items.every(item => {
    const box = item.getBoundingClientRect()
    const edge = document.querySelector('.editor-shell').getBoundingClientRect().left
    return box.left >= edge && item.contains(document.elementFromPoint(box.x + box.width/2, box.y + box.height/2))
  })))
  await stop()
  await start()
  await match(0.8)
  await page.keyboard.press('Control+0')
  await match(1)
  console.log('Windows interface zoom, editor controls, restart and reset passed.')
}

async function checkHiddenFolders() {
  const refs = join(notes, '.git', 'refs', 'heads')
  await mkdir(refs, { recursive: true })
  await writeFile(join(refs, 'test-branch'), 'Test reference', { flag: 'wx' })
  await mkdir(join(notes, '.memory'), { recursive: true })
  const file = join(notes, '.memory', 'example.md')
  await writeFile(file, '# Только просмотр', { flag: 'wx' })
  const toggle = page.getByRole('checkbox', { name: 'Показывать скрытые папки' })
  await settings()
  await tab('Заметки').click()
  assert.equal(await toggle.isChecked(), false)
  await toggle.check()
  await rail('Заметки').click()
  for (const name of ['.git', 'refs', 'heads', 'test-branch']) await button(page, name).click()
  const preview = page.locator('.document-panel pre')
  await preview.filter({ hasText: 'Test reference' }).waitFor()
  await button(page, '.memory').click()
  await button(page, 'example.md').click()
  await preview.filter({ hasText: '# Только просмотр' }).waitFor()
  await page.keyboard.press('Control+s')
  await settings()
  await tab('Заметки').click()
  await toggle.uncheck()
  await rail('Заметки').click()
  await button(page, 'Zoom').waitFor()
  assert.equal(await button(page, '.git').count(), 0)
  assert.equal(await preview.count(), 0)
  assert.equal(await readFile(file, 'utf8'), '# Только просмотр')
  await rail('Чат').click()
  console.log('Read-only hidden folders and nested files passed in WebView2.')
}

async function run() {
  if (lifecycle) await writeFile(join(notes,'zoom.md'), '# Zoom\n\nExample')
  await start()
  if (lifecycle) {
    await checkInterfaceZoom()
    await checkHiddenFolders()
    assert.deepEqual(await invoke('release_current'), [])
    await button(page, 'Выбрать модель').click()
    await page.getByRole('textbox', { name: 'Адрес сервера' }).fill(endpoint)
    await button(page, 'Найти модели').click()
    await button(page, 'Проверить ответ').click()
    await page.getByText('Модель ответила: Готово').waitFor()
    await button(page, 'Готово').click()
    await checkCredentials()
    await checkTemperature()
    const systemPrompt = 'Приводи примеры кода на Rust.'
    await settings()
    await page.getByRole('textbox', {name:'Системный промпт'}).fill(systemPrompt)
    await button(page, 'Сохранить').click()
    await rail('Чат').click()
    await checkWorkspace()
    const { checkLifecycle } = await import('./windows-lifecycle.mjs')
    await checkLifecycle({ app, page, executable, held, requests, open, button, invoke, start, stop, sleep })
    const turn = requests.find(messages => messages.at(-1).content === 'lifecycle-background')
    const instructions = turn.find(m => m.role === 'system')?.content ?? ''
    assert.ok(instructions.startsWith(systemPrompt + '\n\n'), 'Saved system prompt missing after restart')
    assert.ok(chatBodies.filter(body => !body.stream).every(body => !body.messages[0].content.includes(systemPrompt)))
    assert.match(instructions, /Меня зовут Павел/)
    assert.match(instructions, /Называй меня братишкой/)
    assert.match(instructions, /Редактор кода — Zed/)
    assert.match(instructions, /Тестовая среда Windows/)
    assert.doesNotMatch(instructions, /Проверка профиля/)
    assert.deepEqual(errors, [])
    return
  }
  await button(page, 'Новая заметка').click()
  const input = page.getByRole('textbox', { name: 'Имя заметки' })
  await input.fill('Проверка каталога')
  await input.press('Enter')
  await page.getByRole('heading', { name: 'Проверка каталога', level: 2 }).waitFor()
  await detect('notes')
  await settings()
  await detect('settings')
  if (upgrade) {
    assert.deepEqual((await invoke('release_current')).map(item => item.id), ['chat','memory','models'])
    assert.equal(await rail('Автотесты').count(), 0)
    const legacy = await open('chat')
    await button(legacy, 'Новый диалог').waitFor()
    assert.equal(await button(legacy, 'Открыть браузер').count(), 0)
    await button(legacy, 'Новый диалог').click()
    await legacy.getByRole('textbox', {name:'Сообщение'}).fill('Сохранённый черновик')
    await page.waitForFunction(() => localStorage.getItem('my-simple-ai.plugins.release.chat.v1')?.includes('Сохранённый черновик'))
  }
  if (!staged) for (const id of Object.keys(listings)) await install(id)
  if (upgrade) {
    const chat = await open('chat')
    assert.equal(await chat.getByRole('textbox', {name:'Сообщение'}).inputValue(), 'Сохранённый черновик')
    console.log('Previous chat draft survived the upgrade of the signed packages.')
  }
  const models = await open('models')
  const address = models.getByRole('textbox', { name: 'Адрес сервера' })
  if (process.argv.includes('--ollama') || process.argv.includes('--vision')) {
    await address.fill('http://127.0.0.1:11434')
    await button(models, 'Найти модели').click()
    await button(models, 'Проверить ответ').click()
    await models.getByText(/^Модель ответила: .+/).waitFor({ timeout: 135000 })
    console.log('Live Ollama replied through the packaged Models tab.')
    if(process.argv.includes('--vision')){
      const actual=await open('chat')
      await button(actual,'Новый диалог').click()
      await actual.locator('input[type=file]').setInputFiles(join(apps,'src-tauri/icons/icon.png'))
      await actual.getByRole('img',{name:'icon.png'}).waitFor()
      const message=actual.getByRole('textbox',{name:'Сообщение'})
      await message.fill('Что изображено на этой картинке? Ответь двумя словами.')
      await message.press('Enter')
      await actual.locator('.answer, [role=alert]:not([hidden])').first().waitFor({timeout:95000})
      const description=await actual.locator('.answer').first().innerText()
      console.log('Vision result for the app icon:',description.slice(0,130))
      assert.ok(description.trim().length > 0)
      await open('models')
    }
  }
  await address.fill('https://example.com')
  await button(models, 'Найти модели').click()
  await models.getByRole('alert').filter({ hasText: /локальный/ }).waitFor()
  await address.fill(endpoint)
  await button(models, 'Найти модели').click()
  await button(models, 'Проверить ответ').click()
  await models.getByText('Модель ответила: Готово').waitFor()
  const fact = 'Предпочитаю короткие ответы'
  const memory = await open('memory')
  await memory.getByRole('textbox', { name: 'Факт' }).fill(fact)
  await button(memory, 'Сохранить факт').click()
  await memory.getByText('Факт сохранён.').waitFor()
  const chat = await open('chat')
  await button(chat, 'Новый диалог').click()
  await chat.getByRole('checkbox', { name: /Использовать память/ }).check()
  await chat.getByRole('textbox', { name: 'Сообщение' }).fill('Что ты помнишь про меня?')
  await button(chat, 'Отправить').click()
  await chat.getByText('Готово', { exact: true }).first().waitFor()
  assert.ok(requests.some(dialogue => dialogue.some(m => m.role === 'system' && m.content.includes(fact))))
  await (await open('chat', true)).getByRole('heading', { name: 'Чат', exact:true }).waitFor()
  if (process.argv.includes('--chat-check')) {
    await checkChat()
    if (process.argv.includes('--chat-only')) { assert.deepEqual(errors,[]); return }
  }
  for (const light of [false, true]) {
    if (light) { await settings(); await tab('Общие').click(); await page.getByRole('switch', { name: 'Тёмная тема' }).click() }
    for (const id of Object.keys(listings)) {
      const current = await open(id)
      if (id === 'chat') await current.getByRole('complementary', { name: 'Список чатов' }).waitFor()
      if (process.env.MSA_SMOKE_SCREENSHOTS) {
        await current.getByRole('heading').first().waitFor()
        await page.screenshot({ path: join(process.env.MSA_SMOKE_SCREENSHOTS, id + (light ? '-light' : '-dark') + '.png') })
      }
      await detect(id + (light ? '-light' : '-dark'))
      const info = await current.locator('html').evaluate(el => {
        let parentDenied = false, storageDenied = false
        try { parent.document.title } catch { parentDenied = true }
        try { localStorage.length } catch { storageDenied = true }
        return {
          light: el.classList.contains('light'), fits: el.scrollWidth <= el.clientWidth + 1,
          origin: self.origin, parentDenied, storageDenied
        }
      })
      assert.deepEqual(info, { light, fits: true, origin: 'null', parentDenied: true, storageDenied: true }, id)
    }
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1))
  }
  await stop()
  await start()
  await settings()
  await open('memory')
  await frame('memory').getByText(fact, { exact: true }).waitFor()
  await open('chat')
  await frame('chat').getByText('Готово', { exact: true }).waitFor()
  for (const id of Object.keys(listings)) {
    await manager()
    await button(row(id), 'Отключить').click()
    await tab(listings[id][0]).waitFor({ state: 'detached' })
    assert.equal(await rail(listings[id][0]).count(), 0)
    if (id === 'models') {
      await assert.rejects(invoke('release_model_request', { action: 'list', server: endpoint }), /подключ|отключ|установ/i)
      await open('chat')
      await frame('chat').getByText('Готово', { exact: true }).waitFor()
      await frame('chat').getByRole('textbox', { name: 'Сообщение' }).fill('Черновик без модели')
      assert.ok(await button(frame('chat'), 'Отправить').isDisabled())
      await manager()
    }
    await button(row(id), 'Подключить снова').click()
    await open(id)
    if (id === 'models') assert.equal(await frame(id).getByRole('textbox', { name: 'Адрес сервера' }).inputValue(), endpoint + '/v1')
    if (id === 'memory') await frame(id).getByText(fact, { exact: true }).waitFor()
    if (id === 'chat') assert.equal(await frame(id).getByRole('textbox', { name: 'Сообщение' }).inputValue(), 'Черновик без модели')
  }
  for (const id of Object.keys(listings)) {
    await manager()
    await button(row(id), 'Удалить полностью').click()
    await button(page.getByRole('dialog'), 'Отмена').click()
    await tab(listings[id][0]).waitFor()
    await button(row(id), 'Удалить полностью').click()
    await button(page.getByRole('dialog'), 'Удалить').click()
    await tab(listings[id][0]).waitFor({ state: 'detached' })
    assert.equal(await rail(listings[id][0]).count(), 0)
  }
  assert.deepEqual(await invoke('release_current'), [])
  await page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button', { name: 'Заметки', exact: true }).click()
  await page.getByText('Проверка каталога', { exact: true }).first().waitFor()
  assert.deepEqual(errors, [])
  console.log('All three packages, plugin actions, themes, restart, disable, reconnect, removal and notebook isolation passed.')
}
try {
  await run()
} catch (error) {
  if (page && !page.isClosed()) {
    for (const f of page.frames().slice(1)) console.error('Plugin state:', (await f.locator('body').innerText({timeout: 1000}).catch(() => '')).slice(0, 1200))
    console.error('App state:', page.url(), await page.locator('body').innerText({ timeout: 1000 }).catch(() => ''), errors)
  }
  throw error
} finally {
  await stop()
  await close(model)
}

async function detect(name) {
  if (!audit) return
  const target = process.env.MSA_SMOKE_SCREENSHOTS
  assert.ok(target, 'Specify a directory for the audit files.')
  const scan = spawnSync('pwsh.exe', ['-NoProfile','-Command',
    '& $env:MSA_IMPECCABLE detect --cdp $env:MSA_QA_PORT --target tauri.localhost --json; exit $LASTEXITCODE'], {
    env:{...process.env, MSA_QA_PORT:String(debugPort)}, encoding:'utf8', windowsHide:true, timeout:100000, maxBuffer:8*1024*1024
  })
  if (scan.error) throw scan.error
  await writeFile(join(target,name+'.json'),scan.stdout || scan.stderr)
  assert.ok(Array.isArray(JSON.parse(scan.stdout)),scan.stderr)
  console.log('Impeccable',name,JSON.parse(scan.stdout).length,'findings')
}

async function checkCredentials() {
  const server = endpoint + '/compat/v1'
  const hasKey = () => invoke('chat_key', { action:'exists', server })
  try {
    await button(page, 'smoke-local').click()
    await button(page, 'OpenAI-совместимый').click()
    await page.getByLabel('Адрес сервера', {exact:true}).fill(server)
    await page.getByLabel('Имя модели', {exact:true}).fill('test-model')
    await button(page, 'Проверить ответ').click()
    await page.getByRole('alert').filter({hasText:'ключ API'}).waitFor()
    await page.getByLabel('Ключ API', {exact:true}).fill(fixtureKey)
    await button(page, 'Найти модели').click()
    await page.locator('#available-models option[value="smoke-local"]').waitFor({state:'attached'})
    assert.equal(await page.getByLabel('Имя модели', {exact:true}).inputValue(),'test-model')
    await button(page, 'Проверить ответ').click()
    await page.getByText('Модель ответила: Готово').waitFor()
    await button(page,'Готово').click()
    await button(page,'test-model').waitFor()
    assert.match(await button(page,'test-model').getAttribute('title'),/Отвечает/)
    assert.equal(await hasKey(), true)
    assert.equal(await invoke('chat_key', { action:'exists', server:endpoint + '/v1' }), false)
    assert.equal(await page.evaluate(value => JSON.stringify(localStorage).includes(value),fixtureKey), false)
    await stop()
    await start()
    await page.getByLabel('Температура', {exact:true}).selectOption({label:'Средняя'})
    await page.getByRole('textbox', {name:'Сообщение'}).fill('Проверка авторизации')
    await button(page,'Отправить').click()
    await page.locator('.answer').getByText('Готово',{exact:true}).waitFor()
    assert.equal(authorized.at(-1),true)
    assert.equal(chatBodies.find(row => row.messages.at(-1).content === 'Проверка авторизации').temperature, 0.7)
    await button(page,'test-model').click()
    const saved = page.getByRole('region',{name:'Сохранённые модели'})
    assert.equal(await saved.locator('.saved-row').count(),2)
    await saved.locator('.saved-row').filter({hasText:'test-model'}).getByText('Отвечает').waitFor()
    await saved.locator('.saved-row').filter({hasText:'smoke-local'}).getByText('Не проверена').waitFor()
    assert.equal(await page.getByLabel('Ключ API',{exact:true}).inputValue(),'')
    await button(page,'Удалить ключ').click()
    await button(page,'Готово').click()
    await page.getByRole('dialog').waitFor({state:'hidden'})
    assert.equal(await hasKey(),false)
    await button(page,'test-model').click()
    await button(page,'Ollama').click()
    await page.getByLabel('Адрес сервера',{exact:true}).fill(endpoint)
    await button(page,'Найти модели').click()
    await button(page,'Готово').click()
    await button(page,'smoke-local').waitFor()
    assert.equal(authorized.at(-1), false)
    await button(page,'Новый сеанс').click()
    console.log('Compatible API: manual model, authentication, Windows credential isolation, restart and removal passed.')
  } finally {
    if (page && !page.isClosed()) await invoke('chat_key', {action:'remove',server})
  }
}

async function checkTemperature() {
  const level = page.getByRole('combobox',{name:'Температура',exact:true})
  assert.equal(await level.locator('option:checked').textContent(), 'Как у модели')
  for (const [label, expected] of [['Низкая',0.2], ['Средняя',0.7], ['Высокая',1], ['Как у модели',undefined]]) {
    await level.selectOption({label})
    const prompt = 'Температура ' + label
    await page.getByRole('textbox',{name:'Сообщение'}).fill(prompt)
    await button(page,'Отправить').click()
    await page.waitForFunction(() => !document.querySelector('.answer[aria-busy=true]') &&
      !document.querySelector('textarea[aria-label="Сообщение"]').value)
    const body = chatBodies.find(row => row.messages.at(-1).content === prompt)
    assert.equal(body.stream, true)
    assert.equal(Object.hasOwn(body,'temperature'), expected !== undefined)
    assert.equal(body.temperature, expected)
  }
  assert.ok(chatBodies.filter(body => !body.stream).every(body => !Object.hasOwn(body,'temperature')))
  await button(page,'Новый сеанс').click()
  console.log('Windows chat temperature verified for all presets, provider defaults and authenticated requests.')
}

async function checkWorkspace() {
  const icon = await readFile(join(apps, 'src-tauri/icons/icon.png'))
  await page.locator('.chat-workspace input[type=file]').setInputFiles({ name: 'Пример.png', mimeType: 'image/png', buffer: icon })
  await page.getByRole('img', { name: 'Пример.png' }).waitFor()
  await button(page, 'Отправить').click()
  await page.getByText('Изображение получено', { exact: true }).waitFor()
  assert.ok(requests.some(turn => turn.at(-1).content?.[1]?.image_url?.url === 'data:image/png;base64,' + icon.toString('base64')))
  await button(page, 'Новый сеанс').click()
  await page.getByLabel('Температура',{exact:true}).selectOption({label:'Высокая'})
  await page.getByRole('textbox', { name: 'Сообщение' }).fill('Меня зовут Павел')
  await button(page, 'Отправить').click()
  await page.getByText('Рад знакомству!', { exact: true }).waitFor()
  await page.getByText('Ход рассуждений').click()
  await page.locator('.reasoning').getByText('Проверка профиля').waitFor()
  await rail('Память').click()
  await button(page,'Меня зовут Павел').waitFor()
  await rail('Чат').click()
  assert.equal(chatBodies.at(-1).temperature, 1)
  for (const prompt of ['называй меня братишкой', 'Давай про редактор', 'Zed']) {
    await page.getByRole('textbox', { name: 'Сообщение' }).fill(prompt)
    await button(page, 'Отправить').click()
    await page.waitForFunction(() => !document.querySelector('.answer[aria-busy=true]') &&
      !document.querySelector('textarea[aria-label="Сообщение"]').value)
  }
  await rail('Память').click()
  await button(page,'Меня зовут Павел').waitFor()
  await button(page,'Называй меня братишкой').waitFor()
  await button(page,'Редактор кода — Zed').waitFor()
  assert.equal(chatBodies.at(-2).temperature, 1)
  assert.ok(!Object.hasOwn(chatBodies.at(-1),'temperature'))
  await button(page, 'Добавить в «Договорённости»').click()
  await page.getByRole('textbox', { name: 'Запись' }).fill('Тестовая среда Windows')
  await button(page, 'Сохранить').click()
  await page.locator('.collection').getByText('Тестовая среда Windows').waitFor()
  const files = join(notes, '.memory')
  assert.equal(await readFile(join(files, 'USER.md'), 'utf8'), 'Меня зовут Павел\n\nНазывай меня братишкой')
  assert.equal(await readFile(join(files, 'MEMORY.md'), 'utf8'), 'Редактор кода — Zed\n\nТестовая среда Windows')
  await stop()
  await start()
  await rail('Память').click()
  await button(page,'Называй меня братишкой').waitFor()
  await button(page,'Редактор кода — Zed').waitFor()
  console.log('Built-in image upload, reasoning, automatic profile and editable memory files passed.')
}

async function checkChat() {
  let chat=await open('chat')
  await button(chat,'Новый диалог').click()
  await button(chat,'Добавить вложение').click()
  await button(chat,'Добавить файл').waitFor()
  const icon=await readFile(join(apps,'src-tauri/icons/icon.png'))
  const files=chat.locator('input[type=file]')
  await files.setInputFiles({name:'bad.txt',mimeType:'text/plain',buffer:Buffer.from('bad')})
  await chat.getByRole('alert').filter({hasText:'PNG'}).waitFor()
  await files.setInputFiles({name:'Тест.png',mimeType:'image/png',buffer:icon})
  await button(chat,'Убрать Тест.png').click()
  await chat.getByRole('textbox',{name:'Сообщение'}).evaluate((field,bytes)=>{
    const clipboardData=new DataTransfer()
    clipboardData.items.add(new File([Uint8Array.from(bytes)],'Пример.png',{type:'image/png'}))
    field.dispatchEvent(new ClipboardEvent('paste',{clipboardData,bubbles:true,cancelable:true}))
  },Array.from(icon))
  await chat.getByRole('img',{name:'Пример.png'}).waitFor()
  await stop()
  await start()
  chat=await open('chat')
  await chat.getByRole('img',{name:'Пример.png'}).waitFor()
  await button(chat,'Отправить').click()
  await chat.getByText('Изображение получено',{exact:true}).waitFor()
  assert.ok(requests.some(turn=>turn.at(-1).content?.[1]?.image_url?.url === 'data:image/png;base64,'+icon.toString('base64')))
  await button(chat,'Что ты помнишь про меня?').click()
  console.log('File validation, clipboard, draft restart and image-only model request passed.')
}
