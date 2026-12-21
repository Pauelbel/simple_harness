import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { win32 } from 'node:path'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

test('changing the memory folder reloads Markdown, handles cancel and preserves external edits', async t => {
  const server = await preview({ preview: { host: '127.0.0.1', port: 0 } })
  t.after(() => server.close())
  const browser = await chromium.launch(process.env.HARNESS_CHROMIUM
    ? { executablePath: process.env.HARNESS_CHROMIUM } : { channel: 'msedge' })
  t.after(() => browser.close())
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  page.setDefaultTimeout(5000)
  const errors = []
  page.on('pageerror', error => errors.push(error.message))
  const button = name => page.getByRole('button', { name, exact: true })
  const storage = page.getByRole('button', { name: /Место хранения/ })
  await page.addInitScript(() => {
    localStorage.setItem('simple-harness.dialogues.v3', JSON.stringify({
      current: 'plan', projects: [{ id: 'house', name: 'Ремонт' }],
      chats: [{ id: 'plan', projectId: 'house', draft: 'Смета', images: [], skill: 'auto', messages: [] }],
    }))
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await button('Память').waitFor()

  // Replace only the memory IPC after the browser app has started. All documents stay in this map.
  const notes = 'C:\\Заметки\\.memory'
  const other = 'D:\\Работа\\.memory'
  const agreements = root => win32.join(root, 'MEMORY.md')
  const legacy = win32.join(notes, 'sessions', 'plan', 'MEMORY.md')
  const files = new Map([
    [legacy, 'Прежняя запись сеанса'],
    [agreements(notes), 'Домашняя смета'],
    [agreements(other), 'Офисная смета\n\nЗакупки в пятницу'],
    [win32.join(notes, 'USER.md'), 'Личный профиль'],
    [win32.join(other, 'USER.md'), 'Рабочий профиль'],
  ])
  let root = notes
  const choices = [null, other]
  const changes = []
  const writes = []
  await page.exposeFunction('memoryCommand', (command, args) => {
    const info = () => ({ path: root, custom: root !== notes })
    if (command === 'get_memory_root') return info()
    if (command === 'pick_memory_root') return choices.shift()
    if (command === 'set_memory_root') {
      changes.push(args.path)
      root = args.path ?? notes
      return info()
    }
    if (command !== 'read_memory' && command !== 'write_memory') throw Error('Unexpected command ' + command)
    if (args.root !== root) throw Error('Папка памяти изменилась.')
    assert.equal(Object.hasOwn(args, 'session'), false)
    const file = win32.join(root, args.target.toUpperCase() + '.md')
    const content = files.get(file) ?? ''
    if (command === 'read_memory') return content
    writes.push({ file, previous: args.previous })
    if (args.previous !== content) throw Error('Память изменилась. Обновите раздел и повторите правку.')
    files.set(file, args.content)
  })
  await page.evaluate(() => {
    window.isTauri = true
    window.__TAURI_INTERNALS__ = { invoke: window.memoryCommand }
  })

  await button('Память').click()
  await button('Домашняя смета').waitFor()
  await button('Личный профиль').waitFor()
  assert.equal(await button('Прежняя запись сеанса').count(), 0)
  await button('Папка памяти').click()
  await storage.getByText(notes).waitFor()
  await storage.click()
  await page.getByRole('button', { name: /Место хранения/, disabled: false }).waitFor()
  assert.deepEqual(choices, [other])
  assert.deepEqual(changes, [])
  assert.equal(await storage.getByText(notes).isVisible(), true)
  await storage.click()
  await storage.getByText(other).waitFor()
  await button('Общая память').click()
  await button('Рабочий профиль').waitFor()
  await button('Офисная смета').waitFor()
  assert.equal(await button('Домашняя смета').count(), 0)
  assert.deepEqual(writes, [])

  const editor = page.getByRole('dialog', { name: 'Запись памяти' })
  const text = editor.getByRole('textbox')
  await button('Закупки в пятницу').click()
  await text.fill('Закупки в среду')
  await button('Сохранить').click()
  await button('Закупки в среду').waitFor()
  assert.equal(files.get(agreements(other)), 'Офисная смета\n\nЗакупки в среду')
  await button('Офисная смета').click()
  await text.fill('Черновик сметы')
  files.set(agreements(other), 'Правка извне\n\nЗакупки в среду')
  await button('Сохранить').click()
  await editor.getByText(/Память изменилась/).waitFor()
  assert.equal(await text.inputValue(), 'Черновик сметы')
  await button('Отмена').click()
  await button('Правка извне').waitFor()
  assert.equal(files.get(agreements(other)), 'Правка извне\n\nЗакупки в среду')
  assert.deepEqual(writes, [
    { file: agreements(other), previous: 'Офисная смета\n\nЗакупки в пятницу' },
    { file: agreements(other), previous: 'Офисная смета\n\nЗакупки в среду' },
  ])

  await button('Папка памяти').click()
  await button('Использовать папку заметок').click()
  await storage.getByText(notes).waitFor()
  await button('Общая память').click()
  await button('Домашняя смета').waitFor()
  assert.equal(await button('Правка извне').count(), 0)
  await button('Личный профиль').waitFor()
  assert.equal(await button('Рабочий профиль').count(), 0)
  assert.equal(files.get(legacy), 'Прежняя запись сеанса')
  assert.deepEqual(changes, [other, null])
  assert.equal(writes.length, 2)
  assert.deepEqual(errors, [])
})
