import assert from 'node:assert/strict'
import { before, after, test } from 'node:test'
import { createRequire } from 'node:module'
import { pathToFileURL } from 'node:url'

const appRequire = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = appRequire('playwright-core')
const { preview } = await import(pathToFileURL(appRequire.resolve('vite')).href)

let server, browser, origin
before(async () => {
  server = await preview({ preview: { host: '127.0.0.1', port: 0 } })
  origin = 'http://127.0.0.1:' + server.httpServer.address().port
  browser = await chromium.launch({ channel: 'msedge' })
})
after(async () => {
  try { await browser?.close() } finally { await server?.close() }
})

test('offline notebook creates, searches and opens a note at 900px', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 }, offline: false })
  t.after(() => page.close())
  await page.route('**/*', route => route.request().url().startsWith(origin + '/') ? route.continue() : route.abort())
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  await page.goto(origin)
  await page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button', { name: 'Заметки' }).click()
  assert.equal(await page.title(), 'Simple Harness')
  const icon = await page.locator('link[rel="icon"]').evaluate(async link => {
    const image = new Image()
    image.src = link.href
    await image.decode()
    return [image.naturalWidth, image.naturalHeight]
  })
  assert.deepEqual(icon, [512, 512])
  await page.getByRole('button', { name: 'Новая заметка' }).click()
  await page.getByRole('textbox', { name: 'Имя заметки' }).fill('Проверка ядра')
  await page.getByRole('textbox', { name: 'Имя заметки' }).press('Enter')
  await page.getByRole('heading', { name: 'Проверка ядра', level: 2 }).waitFor()
  await page.locator('.editor-shell .ProseMirror h1').click()
  await page.keyboard.press('End')
  await page.keyboard.insertText(' приложения')
  await page.keyboard.press('Enter')
  await page.keyboard.insertText('Тестовый абзац')
  await page.keyboard.press('Control+s')
  const result = page.locator('.note-card', { hasText: 'Проверка ядра приложения' })
  await result.waitFor()
  await page.getByRole('button', { name: 'Поиск заметок', exact: true }).click()
  const search = page.getByRole('textbox', { name: 'Поиск заметок' })
  await search.fill('ядра')
  assert.equal(await page.locator('.note-card').count(), 1)
  await search.fill('тестовый абзац')
  await result.waitFor()
  await search.press('Escape')
  assert.equal(await page.evaluate(() => document.activeElement?.getAttribute('aria-label')), 'Поиск заметок')
  const buttons = await page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button').all()
  assert.deepEqual(await Promise.all(buttons.map(b => b.getAttribute('aria-label'))), ['Чат', 'Заметки', 'Навыки', 'Память', 'Настройки'])
  await page.getByRole('button', { name: 'Настройки', exact:true }).click()
  const theme = page.getByRole('switch', { name: 'Тёмная тема' })
  await theme.click()
  assert.equal(await theme.getAttribute('aria-checked'), 'false')
  await page.reload()
  await page.getByRole('button', { name: 'Настройки', exact:true }).click()
  assert.equal(await theme.getAttribute('aria-checked'), 'false')
  assert.equal(await page.getByRole('navigation', { name: 'Разделы настроек' }).getByRole('button').count(), 3)
  assert.deepEqual(errors, [])
})


async function externalNotebook(t, theme = 'dark') {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  page.setDefaultTimeout(7500)
  await page.addInitScript(value => localStorage.setItem('my-simple-ai.theme', value), theme)
  await page.goto(origin)
  // Only replace notebook IPC after the browser app has started. Files stay in this page.
  await page.evaluate(() => {
    window.disk = { folders: ['Проект'], files: { 'Проект/План.md': '# План\n\nИсходный текст' }, writes: [], scans: 0 }
    window.__TAURI_INTERNALS__ = { invoke: async (cmd, args) => {
      const { folders, files, writes } = window.disk
      if (cmd === 'get_notes_root') return 'fixture'
      if (cmd === 'list_library') {
        window.disk.scans++
        return {
          folders: [...folders],
          notes: Object.keys(files).map(path => ({ path, title: path.split('/').pop().slice(0, -3), excerpt: '' })),
        }
      }
      if (cmd === 'read_note' && args.path in files) return files[args.path]
      if (cmd === 'save_note') {
        writes.push(args)
        if (files[args.path] !== args.expected) throw 'Заметка изменена'
        files[args.path] = args.content
        return { path: args.path, title: args.content.match(/^# (.*)$/m)?.[1], excerpt: args.content.split('\n\n')[1] }
      }
      if (cmd === 'create_note') {
        const path = args.title + '.md'
        if (args.folder || path in files) throw 'Некорректный путь для копии'
        files[path] = args.content
        return { path, title: args.title, excerpt: '' }
      }
      if (cmd === 'trash_folder' && !folders.includes(args.path)) throw 'Файл или папка перемещены или удалены.'
      throw Error('Unexpected command ' + cmd)
    } }
  })
  const nav = page.getByRole('navigation', { name: 'Разделы приложения' })
  const notes = nav.getByRole('button', { name: 'Заметки' })
  await notes.click()
  const editor = page.locator('.editor-shell .ProseMirror')
  await editor.getByText('Исходный текст').waitFor()
  return { page, editor, nav, notes }
}

test('a saved heading and paragraph update the filtered list without another scan', async t => {
  const { page, editor } = await externalNotebook(t)
  await page.getByRole('button', { name: 'Поиск заметок', exact: true }).click()
  const search = page.getByRole('textbox', { name: 'Поиск заметок' })
  await search.fill('изменение')
  await page.getByText('Ничего не найдено').waitFor()
  const scans = await page.evaluate(() => window.disk.scans)
  await editor.locator('h1').click()
  await page.keyboard.press('End')
  await page.keyboard.insertText(' закупок')
  await editor.getByText('Исходный текст').click()
  await page.keyboard.press('End')
  await page.keyboard.insertText(' изменение')
  await page.keyboard.press('Control+s')
  const result = page.locator('.note-card', { hasText: 'План закупок' })
  await result.waitFor()
  assert.equal(await search.inputValue(), 'изменение')
  await search.fill('закупок')
  await result.waitFor()
  assert.equal(await page.evaluate(() => window.disk.scans), scans)
})

test('the open editor retains its scroll, selection and undo through chat and a theme change', async t => {
  const { page, editor, nav, notes } = await externalNotebook(t)
  await page.evaluate(() => {
    const lines = Array.from({ length: 60 }, (_, i) => 'Строка ' + i)
    window.disk.files['Проект/План.md'] = ['# План', ...lines].join('\n\n')
    window.dispatchEvent(new Event('focus'))
  })
  const middle = editor.getByText('Строка 30', { exact: true })
  await middle.click()
  await page.keyboard.press('End')
  await page.keyboard.insertText(' правка')
  await page.keyboard.press('Shift+Home')
  const scroll = () => page.locator('.editor-shell').evaluate(el => el.scrollTop)
  const previous = await scroll()
  assert.ok(previous > 0)
  await editor.evaluate(el => { window.originalEditor = el })
  await nav.getByRole('button', { name: 'Чат' }).click()
  await editor.waitFor({ state: 'hidden' })
  const input = page.getByRole('textbox', { name: 'Сообщение', exact: true })
  await input.fill('Отдельный черновик')
  assert.ok(await input.evaluate(el => el.dispatchEvent(new KeyboardEvent('keydown', {
    key: 's', ctrlKey: true, cancelable: true, bubbles: true,
  }))))
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  await page.getByRole('switch', { name: 'Тёмная тема' }).click()
  await notes.click()
  await editor.waitFor()
  assert.ok(await editor.evaluate(el => el === window.originalEditor))
  assert.ok(Math.abs(await scroll() - previous) <= 1)
  assert.equal(await page.evaluate(() => getSelection().toString()), 'Строка 30 правка')
  await page.keyboard.press('Control+z')
  await middle.waitFor()
  await nav.getByRole('button', { name: 'Чат' }).click()
  assert.equal(await input.inputValue(), 'Отдельный черновик')
})

test('focus and returning to notes refresh the tree and clean editor, including a stale delete', async t => {
  const { page, editor, nav, notes } = await externalNotebook(t)
  await page.evaluate(() => {
    window.disk.files['Проект/План.md'] = '# План\n\nИзменение с диска'
    window.disk.folders.push('Снаружи')
    window.dispatchEvent(new Event('focus'))
  })
  await editor.getByText('Изменение с диска').waitFor()
  await page.getByRole('button', { name: 'Снаружи' }).waitFor()
  await nav.getByRole('button', { name: 'Чат' }).click()
  await page.evaluate(() => {
    window.disk.folders = ['Новая папка']
    window.disk.files = { 'Новая папка/Новая.md': 'Текст' }
  })
  await notes.click()
  await page.locator('.note-card', { hasText: 'Новая' }).waitFor()
  await editor.waitFor({ state: 'detached' })
  assert.equal(await page.locator('.folder-select', { hasText: 'Проект' }).count(), 0)
  const folder = page.locator('.folder-select', { hasText: 'Новая папка' })
  await folder.click({ button: 'right' })
  await page.getByRole('menuitem', { name: 'Удалить' }).click()
  await page.evaluate(() => { window.disk.folders = []; window.disk.files = {} })
  const dialog = page.getByRole('dialog', { name: 'Удалить папку?' })
  await dialog.getByRole('button', { name: 'Удалить', exact: true }).click()
  await dialog.getByText(/перемещены или удалены/).waitFor()
  await folder.waitFor({ state: 'detached' })
  assert.equal(await page.locator('.note-card').count(), 0)
})

for (const theme of ['dark', 'light']) {
  test('external changes preserve the draft and allow a safe copy in ' + theme, async t => {
    const { page, editor } = await externalNotebook(t, theme)
    const input = editor.getByText('Исходный текст')
    await input.click()
    await page.keyboard.press('End')
    await page.keyboard.insertText(' плюс правка')
    await page.keyboard.press('Control+s')
    await page.waitForFunction(() => window.disk.files['Проект/План.md']?.includes('плюс правка'))
    await page.evaluate(() => {
      window.originalEditor = document.querySelector('.editor-shell .ProseMirror')
      window.disk.folders.push('Новая')
      window.dispatchEvent(new Event('focus'))
    })
    await page.getByRole('button', { name: 'Новая', exact: true }).waitFor()
    assert.ok(await editor.evaluate(el => el === window.originalEditor))
    await page.keyboard.insertText(' черновик')
    await page.evaluate(mode => {
      if (mode === 'light') {
        window.disk.folders = []
        window.disk.files = {}
        window.dispatchEvent(new Event('focus'))
      } else {
        window.disk.files['Проект/План.md'] = 'Версия извне'
      }
    }, theme)
    if (theme === 'dark') await page.keyboard.press('Control+s')
    const copy = page.getByRole('button', { name: 'Сохранить копию' })
    await copy.waitFor()
    assert.match(await editor.innerText(), /плюс правка черновик/)
    assert.ok(await page.locator('.document-panel').evaluate(el => el.scrollWidth <= el.clientWidth))
    await page.keyboard.press('Control+s')
    await copy.click()
    await copy.waitFor({ state: 'detached' })
    const { files, writes } = await page.evaluate(() => window.disk)
    assert.equal(writes.length, theme === 'dark' ? 2 : 1)
    assert.equal(files['Проект/План.md'], theme === 'dark' ? 'Версия извне' : undefined)
    const recovered = Object.keys(files).find(key => key.startsWith('Черновик '))
    assert.match(files[recovered], /плюс правка черновик/)
  })
}

for (const theme of ['dark', 'light']) test('hidden folders are opt-in, lazy and read-only in ' + theme, async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  page.setDefaultTimeout(5000)
  await page.addInitScript(value => localStorage.setItem('my-simple-ai.theme', value), theme)
  await page.goto(origin)
  // Install notebook IPC after startup so the application itself stays in browser mode.
  const attachDisk = () => page.evaluate(() => {
    window.reads = []
    window.unexpected = []
    window.__TAURI_INTERNALS__ = { invoke: async (cmd, { path, showHidden } = {}) => {
      if (cmd === 'get_notes_root') return 'fixture'
      if (cmd === 'list_library') return {
        folders: ['Проект'], notes: [{ path: 'Проект/План.md', title: 'План', excerpt: '' }],
        hiddenFolders: showHidden ? ['.git', '.memory', 'Проект/.скрытая'] : [],
      }
      if (cmd === 'read_note' && path === 'Проект/План.md') return '# План'
      if (cmd === 'list_hidden_folder') {
        window.reads.push(path)
        if (path === '.git') return { folders: ['.git/refs'], files: ['.git/HEAD', '.git/index'] }
        if (path === '.memory') return { folders: [], files: ['.memory/USER.md'] }
      }
      if (cmd === 'read_hidden_file') {
        window.reads.push(path)
        if (path === '.git/HEAD') return 'ref: refs/heads/master'
        if (path === '.git/index') throw 'Двоичный файл нельзя показать.'
        if (path === '.memory/USER.md') return '# Предпочтения пользователя'
      }
      window.unexpected.push([cmd, path])
      throw Error('Unexpected command ' + cmd + ' ' + path)
    } }
  })
  const button = name => page.getByRole('button', { name, exact: true })
  const notes = page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button', { name: 'Заметки' })
  const toggle = page.getByRole('checkbox', { name: 'Показывать скрытые папки' })
  async function settings() {
    await button('Настройки').click()
    await page.getByRole('navigation', { name: 'Разделы настроек' }).getByRole('button', { name: 'Заметки' }).click()
  }
  const cards = page.locator('.note-card')
  const file = name => cards.filter({ hasText: name })
  const preview = page.locator('.document-panel pre')
  await attachDisk()
  await notes.click()
  await file('План').waitFor()
  assert.equal(await button('.git').count(), 0)
  await settings()
  assert.equal(await toggle.isChecked(), false)
  await toggle.check()
  assert.deepEqual(await page.evaluate(() => window.unexpected), [])
  await page.reload()
  await attachDisk()
  await settings()
  assert.ok(await toggle.isChecked())
  await notes.click()
  await button('Развернуть Проект').click()
  await button('.скрытая').waitFor()
  assert.deepEqual(await page.evaluate(() => window.reads), [])
  await button('Развернуть .git').click()
  await button('refs').waitFor()
  assert.deepEqual(await page.evaluate(() => window.reads), ['.git'])
  await button('.git').click()
  await file('HEAD').waitFor()
  assert.deepEqual((await cards.allInnerTexts()).sort(), ['HEAD', 'index'])
  assert.ok(await page.evaluate(() => window.reads.every(path => path === '.git')))
  assert.ok(await button('Новая папка').isDisabled())
  assert.ok(await button('Новая заметка').isDisabled())
  await file('HEAD').click()
  await page.getByText('Только чтение').waitFor()
  assert.equal(await preview.textContent(), 'ref: refs/heads/master')
  assert.ok(await preview.evaluate(el => !el.isContentEditable))
  await file('index').click()
  await page.getByText('Двоичный файл нельзя показать.').waitFor()
  assert.equal(await preview.filter({ hasText: 'refs/heads' }).count(), 0)
  await button('Все заметки').click()
  await file('План').waitFor()
  assert.equal(await cards.count(), 1)
  assert.ok(await button('Новая заметка').isEnabled())

  await button('.memory').click()
  const user = file('USER.md')
  await user.click()
  await preview.filter({ hasText: '# Предпочтения пользователя' }).waitFor()
  for (const entry of [button('.memory'), user]) {
    await entry.press('F2')
    assert.equal(await page.getByRole('textbox', { name: /Новое имя/ }).count(), 0)
    await entry.press('Shift+F10')
    assert.equal(await page.getByRole('menuitem', { name: 'Удалить' }).count(), 0)
  }
  await page.keyboard.press('Control+s')
  assert.ok(await page.locator('.document-panel').evaluate(el => el.scrollWidth <= el.clientWidth))
  await settings()
  await toggle.uncheck()
  await notes.click()
  await file('План').waitFor()
  assert.deepEqual(await page.locator('.folder-select').allInnerTexts(), ['Проект'])
  assert.equal(await user.count(), 0)
  assert.equal(await preview.count(), 0)
  assert.deepEqual(await page.evaluate(() => window.unexpected), [])
})

test('long folder titles stay inside the notebook list at minimum width', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  await page.goto(origin)
  await page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button', { name: 'Заметки' }).click()
  const name = '1'.repeat(75)
  await page.getByRole('button', { name: 'Новая папка' }).click()
  const input = page.getByRole('textbox', { name: 'Имя папки' })
  await input.fill(name)
  await input.press('Enter')
  await page.getByRole('button', { name, exact: true }).click()
  const heading = page.locator('.library-panel .panel-heading')
  await heading.getByText('Заметки', { exact: true }).waitFor()
  const layout = await heading.evaluate(header => {
    const title = document.querySelector('.folder-select[aria-current] span')
    const count = header.querySelector('span')
    return {
      truncated: title.scrollWidth > title.clientWidth,
      countFits: count.getBoundingClientRect().right <= header.getBoundingClientRect().right,
    }
  })
  assert.equal(layout.countFits, true, 'the note count must stay inside the list header')
  assert.equal(layout.truncated, true, 'the long title must be clipped, not expand the column')
  assert.equal(await page.getByRole('button', { name, exact: true }).getAttribute('title'), name)
})

test('notebook commits names on blur and exposes rename and delete from the context menu', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  await page.goto(origin)
  await page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button', { name: 'Заметки' }).click()
  await page.getByRole('button', { name: 'Новая папка' }).click()
  const folderInput = page.getByRole('textbox', { name: 'Имя папки' })
  await folderInput.fill('Пробная папка')
  await page.locator('.topbar h1').click()
  const folder = page.getByRole('button', { name: 'Пробная папка', exact: true })
  await folder.waitFor()
  await page.getByRole('button', { name: 'Новая заметка' }).click()
  await page.getByRole('textbox', { name: 'Имя заметки' }).fill('Старое имя')
  await page.locator('.topbar h1').click()
  await page.getByRole('heading', { name: 'Старое имя', level: 2 }).waitFor()
  await page.getByRole('button', { name: 'Старое имя', exact: true }).dblclick()
  const title = page.getByRole('textbox', { name: 'Новое имя заметки' })
  await title.fill('Новое имя')
  await title.press('Enter')
  const note = page.getByRole('button', { name: 'Новое имя', exact: true })
  await note.waitFor()
  await note.click({ button: 'right' })
  await page.getByRole('menuitem', { name: 'Удалить' }).click()
  await page.getByRole('dialog', { name: 'Удалить заметку?' }).getByRole('button', { name: 'Отмена' }).click()
  await note.waitFor()
  await folder.click({ button: 'right' })
  await page.getByRole('menuitem', { name: 'Редактировать' }).click()
  const newFolder = page.getByRole('textbox', { name: 'Новое имя папки' })
  await newFolder.fill('Переименованная папка')
  await page.locator('.topbar h1').click()
  await note.waitFor()
  const renamedFolder = page.getByRole('button', { name: 'Переименованная папка', exact: true })
  await renamedFolder.click({ button: 'right' })
  await page.getByRole('menuitem', { name: 'Удалить' }).click()
  await page.getByRole('dialog', { name: 'Удалить папку?' }).getByRole('button', { name: 'Удалить', exact: true }).click()
  await renamedFolder.waitFor({ state: 'detached' })
  await note.waitFor({ state: 'detached' })
})

test('pins belong to their own folders or notes and only pinned rows show a pushpin', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  await page.goto(origin)
  await page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button', { name: 'Заметки' }).click()
  const folder = page.getByRole('button', { name: 'Идеи', exact: true })
  const note = page.getByRole('button', { name: 'Интерфейс', exact: true })
  await note.waitFor()
  assert.equal(await page.locator('.list-pin, .pin-indicator').count(), 0)
  await folder.click({ button: 'right' })
  await page.getByRole('menuitem', { name: 'Закрепить', exact: true }).click()
  assert.equal(await page.locator('.folder-select').first().innerText(), 'Идеи')
  await note.click({ button: 'right' })
  await page.getByRole('menuitem', { name: 'Закрепить', exact: true }).click()
  assert.equal(await page.locator('.note-card').first().innerText(), 'Интерфейс')
  assert.equal(await page.locator('.pin-indicator').count(), 2)
  await page.reload()
  await page.getByRole('navigation', { name: 'Разделы приложения' }).getByRole('button', { name: 'Заметки' }).click()
  await page.locator('.pin-indicator').first().waitFor()
  assert.equal(await page.locator('.pin-indicator').count(), 2)
  for (const entry of [folder, note]) {
    await entry.click({ button: 'right' })
    await page.getByRole('menuitem', { name: 'Открепить', exact: true }).click()
  }
  assert.equal(await page.locator('.pin-indicator').count(), 0)
})

test('three settings tabs separate storage, appearance and models in both themes', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  await page.goto(origin)
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  const nav = page.getByRole('navigation', { name: 'Разделы настроек' })
  assert.deepEqual(await nav.getByRole('button').allTextContents(), ['Общие', 'Заметки', 'Модели'])
  const font = page.getByLabel('Шрифт интерфейса')
  assert.equal(await font.inputValue(), 'system')
  for (const [id, family] of [['tahoma', 'Tahoma'], ['trebuchet', 'Trebuchet MS'], ['georgia', 'Georgia'], ['consolas', 'Consolas']]) {
    await font.selectOption(id)
    assert.equal(await page.locator('.app-frame').getAttribute('data-interface-font'), id)
    assert.ok((await page.locator('.font-preview').evaluate(el => getComputedStyle(el).fontFamily)).includes(family))
    assert.ok((await page.getByRole('navigation', { name: 'Разделы настроек' }).evaluate(el => getComputedStyle(el).fontFamily)).includes(family))
  }
  await page.getByRole('switch', { name: 'Тёмная тема' }).click()
  assert.match(await page.locator('.app-frame').getAttribute('class'), /light/)
  assert.equal(await page.locator('.app-frame').getAttribute('data-interface-font'), 'consolas')
  await nav.getByRole('button', { name: 'Заметки', exact: true }).click()
  await page.getByText('Папка заметок', { exact: true }).waitFor()
  assert.equal(await font.count(), 0)
  await nav.getByRole('button', { name: 'Модели' }).click()
  await page.getByRole('heading', { name: 'Модель', exact: true }).waitFor()
  await page.getByRole('button', {name: 'OpenAI-совместимый'}).waitFor()
  assert.equal(await page.getByText('Папка заметок', { exact: true }).count(), 0)
  assert.equal(await page.locator('.workspace').evaluate(el => el.scrollWidth <= el.clientWidth), true)
  await page.reload()
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  assert.equal(await font.inputValue(), 'consolas')
  assert.match(await page.locator('.app-frame').getAttribute('class'), /light/)
})

test('old local modules cannot restore removed navigation items', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  await page.addInitScript(() => {
    localStorage.setItem('my-simple-ai.module-registry.v1', JSON.stringify([{
      installed: true, value:true, version:'0.1.0', manifest:{
        schemaVersion:1, id:'autotests-preview', label:'Автотесты', description:'Сохранённый модуль',
        setting:{label:'Пример', default:true}
      }
    }]))
  })
  await page.goto(origin)
  await page.getByRole('button', { name: 'Настройки', exact: true }).click()
  assert.equal(await page.getByRole('button', {name: 'Плагины', exact: true}).count(), 0)
  assert.equal(await page.getByText(/Автотесты|Тестовый модуль/).count(), 0)
  assert.ok(await page.evaluate(() => localStorage.getItem('my-simple-ai.module-registry.v1').includes('autotests-preview')))
})

test('short notes keep compact paragraph spacing at different heights and zoom levels', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  page.setDefaultTimeout(5000)
  await page.goto(origin)
  await page.getByRole('button', { name: 'Заметки', exact: true }).click()
  await page.getByRole('button', { name: 'Новая заметка' }).click()
  const title = page.getByRole('textbox', { name: 'Имя заметки' })
  await title.fill('Интервалы')
  await title.press('Enter')
  const editor = page.locator('.editor-shell .ProseMirror')
  await editor.locator('h1').filter({ hasText: 'Интервалы' }).click()
  await page.keyboard.press('End')
  for (const line of ['Первый абзац', 'Второй абзац', 'Третий абзац']) {
    await page.keyboard.press('Enter')
    await page.keyboard.insertText(line)
  }
  async function measure() {
    return editor.evaluate(root => {
      const [a, b] = root.querySelectorAll(':scope > p')
      const h = root.querySelector('h1').getBoundingClientRect()
      const first = a.getBoundingClientRect()
      const font = parseFloat(getComputedStyle(a).fontSize)
      return {
        indent: h.top - root.getBoundingClientRect().top,
        afterTitle: first.top - h.bottom,
        step: b.getBoundingClientRect().top - first.top,
        font,
      }
    })
  }
  const small = await measure()
  await page.setViewportSize({width:1220, height:960})
  const tall = await measure()
  assert.ok(Math.abs(tall.step - small.step) < 1, 'paragraphs must not stretch to fill the viewport')
  for (let i = 0; i < 3; i++) await editor.evaluate(el =>
    el.dispatchEvent(new WheelEvent('wheel', {ctrlKey:true, deltaY:100, bubbles:true, cancelable:true})))
  const zoomed = await measure()
  assert.ok(zoomed.font < small.font)
  for (const layout of [small, tall, zoomed]) {
    assert.ok(layout.indent <= 16, JSON.stringify(layout))
    assert.ok(layout.afterTitle >= 0 && layout.afterTitle <= layout.font * .8, JSON.stringify(layout))
    assert.ok(layout.step >= layout.font * 1.3 && layout.step <= layout.font * 2.1, JSON.stringify(layout))
  }
})

test('code, tables and lists fit the narrow notebook in both themes', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  page.setDefaultTimeout(5000)
  await page.goto(origin)
  const editor = page.locator('.editor-shell .ProseMirror')
  for (const dark of [true, false]) {
    if (!dark) {
      await page.getByRole('button', { name: 'Настройки', exact: true }).click()
      await page.getByRole('switch', { name: 'Тёмная тема' }).click()
    }
    await page.getByRole('navigation', {name: 'Разделы приложения'}).getByRole('button', { name: 'Заметки' }).click()
    const code = editor.locator('.milkdown-code-block')
    await code.scrollIntoViewIfNeeded()
    await code.locator('.cm-line').first().waitFor()
    assert.match(await code.locator('.cm-content').innerText(), /from pathlib import Path/)
    assert.ok(await code.getByRole('button', { name: 'Скопировать код' }).isVisible())
    assert.equal(await editor.locator('table tr').count(), 3)
    assert.equal(await editor.locator('li').count(), 2)
    const bar = page.locator('.milkdown-top-bar')
    assert.ok(await bar.evaluate(el => el.offsetHeight <= 34 && el.scrollWidth <= el.clientWidth),
      'the formatting toolbar should fit on one line at the minimum default width')
    const layout = await editor.evaluate(root => {
      const height = selector => root.querySelector(selector).getBoundingClientRect().height
      return { overflow: root.scrollWidth - root.clientWidth,
        row: height('table tr'), item: height('li'), codeLine: height('.cm-line') }
    })
    assert.ok(layout.overflow <= 1 && layout.row <= 34 && layout.item <= 28 && layout.codeLine <= 22, JSON.stringify(layout))
  }
})

test('a code block inserted from the toolbar survives switching notes', async t => {
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  t.after(() => page.close())
  page.setDefaultTimeout(5000)
  await page.goto(origin)
  await page.getByRole('button', { name: 'Заметки', exact: true }).click()
  await page.getByRole('button', { name: 'Новая заметка' }).click()
  const title = page.getByRole('textbox', { name: 'Имя заметки' })
  await title.fill('Код в заметке')
  await title.press('Enter')
  const editor = page.locator('.editor-shell .ProseMirror')
  await editor.locator('h1').filter({hasText: 'Код в заметке'}).click()
  await page.keyboard.press('End')
  await page.keyboard.press('Enter')
  await page.getByRole('button', {name: 'Блок кода', exact: true}).click()
  const code = editor.locator('.cm-content')
  await code.click()
  await page.keyboard.insertText('const answer = 6 * 7')
  await code.getByText('const answer = 6 * 7', {exact: true}).waitFor()
  await page.keyboard.press('Control+s')
  await page.locator('.note-card').filter({hasText: 'Интерфейс'}).click()
  await editor.locator('h1').filter({hasText: 'Интерфейс'}).waitFor()
  await page.locator('.note-card').filter({hasText: 'Код в заметке'}).click()
  await code.getByText('const answer = 6 * 7', {exact: true}).waitFor()
  assert.ok(await editor.evaluate(el => el.scrollWidth <= el.clientWidth))
})

test('interface zoom covers all screens, survives a reload and leaves note text settings intact', async t => {
  const page = await browser.newPage({viewport:{width:900,height:600}})
  t.after(() => page.close())
  page.setDefaultTimeout(4000)
  await page.goto(origin)
  const button = name => page.getByRole('button',{name,exact:true})
  const chatWidth = async () => (await page.locator('.history').boundingBox()).width
  const railWidth = async () => (await page.locator('.rail').boundingBox()).width
  const original = await chatWidth()
  const input = page.getByRole('textbox',{name:'Сообщение',exact:true})
  await button('Новый проект').click()
  await page.getByLabel('Название проекта', {exact:true}).fill('Проверка масштаба')
  await button('Создать').click()
  await input.fill('Не терять черновик')
  await input.press('Control+-')
  assert.ok(await chatWidth() < original - 3)
  await button('Заметки').click()
  const title = page.locator('.editor-shell .ProseMirror h1').first()
  await title.click()
  const font = () => title.evaluate(el => getComputedStyle(el).fontSize)
  const before = await font()
  await page.keyboard.press('Control+-')
  assert.equal(await font(),before)
  const compactRail = await railWidth()
  assert.ok(compactRail < 66 * 0.85)
  await page.reload()
  await input.waitFor()
  assert.ok(Math.abs(await chatWidth() - original * 0.8) < 2)
  assert.equal(await input.inputValue(),'Не терять черновик')
  await button('Настройки').click()
  const scale = page.getByLabel('Масштаб интерфейса',{exact:true})
  assert.equal(await scale.inputValue(),'80')
  await page.keyboard.press('Control+=')
  assert.equal(await scale.inputValue(),'90')
  await page.keyboard.press('Control+0')
  assert.ok(await railWidth() > compactRail)
  await scale.selectOption('70')
  await button('Чат').click()
  assert.ok(await chatWidth() < original * 0.78)
  await button('Выбрать модель').click()
  await page.keyboard.press('Control+0')
  assert.equal(await chatWidth(),original)
  await page.getByRole('dialog').waitFor()
})

test('block tools are fully clickable inside the note, including code blocks and compact zoom', async t => {
  const page = await browser.newPage({viewport:{width:900,height:600}})
  t.after(() => page.close())
  page.setDefaultTimeout(3500)
  await page.goto(origin)
  await page.getByRole('button',{name:'Заметки',exact:true}).click()
  const editor = page.locator('.editor-shell .ProseMirror')
  for (const pass of [0,1]) {
    if (pass) await page.keyboard.press('Control+-')
    for (const selector of ['h1','p','.milkdown-code-block']) {
      await editor.locator(selector).first().hover({position:{x:14,y:10}})
      const tools = page.locator('.milkdown-block-handle[data-show=true]')
      await tools.waitFor()
      await page.waitForFunction(() => {
        const bar = document.querySelector('.milkdown-block-handle[data-show=true]')
        if (!bar) return false
        const shell = document.querySelector('.editor-shell').getBoundingClientRect()
        const buttons = [...bar.querySelectorAll('.operation-item')]
        return buttons.length === 2 && buttons.every(el => {
          const {x,y,width,height} = el.getBoundingClientRect()
          return x > shell.left && x + width < shell.right && el.contains(document.elementFromPoint(x + width/2, y + height/2))
        })
      }, null, {timeout:1800})
    }
  }
  await page.getByLabel('Добавить блок',{exact:true}).click()
  await page.locator('.milkdown-slash-menu[data-show=true]').waitFor()
})

test('wide saved panels leave room for the editor and resize immediately at minimum width', async t => {
  const page = await browser.newPage({viewport:{width:900,height:600}})
  t.after(() => page.close())
  page.setDefaultTimeout(3500)
  await page.addInitScript(() => {
    localStorage.setItem('my-simple-ai-note-folder-width','300')
    localStorage.setItem('my-simple-ai-note-list-width','330')
  })
  await page.goto(origin)
  await page.getByRole('button',{name:'Заметки',exact:true}).click()
  await page.locator('.editor-shell .ProseMirror h1').first().waitFor()
  const editor = page.locator('.editor-shell')
  const before = await editor.boundingBox()
  assert.ok(before.width >= 350)
  const divider = page.getByRole('separator',{name:'Ширина списка заметок'})
  await divider.press('ArrowLeft')
  assert.ok((await editor.boundingBox()).width >= before.width + 11)
  await page.setViewportSize({width:1220,height:780})
  await page.waitForFunction(() => document.querySelector('.folder-panel').clientWidth >= 299)
})
