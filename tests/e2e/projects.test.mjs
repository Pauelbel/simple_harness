import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

async function openProjects(t, history, theme = 'dark') {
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
  const project = name => button('Проект «' + name + '»')
  const input = page.getByRole('textbox', { name: 'Сообщение', exact: true })
  const search = page.getByRole('searchbox', { name: 'Поиск по чатам' })
  if (history) await page.addInitScript(({ history, theme }) => {
    const key = 'simple-harness.dialogues.v3'
    if (localStorage.getItem(key)) return
    localStorage.setItem('my-simple-ai.theme', theme)
    localStorage.setItem(key, JSON.stringify(history))
    localStorage.setItem('simple-harness.chat-tabs.v1', JSON.stringify(history.chats.map(chat => chat.id)))
  }, { history, theme })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await project('Личное').waitFor()
  return { page, button, project, input, search, errors }
}

function failNextWrite(page) {
  return page.evaluate(() => {
    const original = Storage.prototype.setItem
    Storage.prototype.setItem = function (key, value) {
      if (key === 'simple-harness.dialogues.v3') {
        Storage.prototype.setItem = original
        throw new DOMException('Synthetic failure', 'QuotaExceededError')
      }
      return original.call(this, key, value)
    }
  })
}

test('projects group sessions, preserve drafts and keep tabs in the selected project', async t => {
  const { page, button, project, input, search, errors } = await openProjects(t)
  const field = page.getByRole('textbox', { name: 'Название проекта' })
  await input.fill('Список покупок')
  await button('Новый проект').click()
  assert.equal(await button('Создать').isDisabled(), true)
  await field.fill(' личное ')
  await field.press('Enter')
  await page.getByRole('dialog').getByRole('alert').waitFor()
  await field.fill('Квартира')
  await button('Создать').click()
  assert.equal(await input.inputValue(), '')
  assert.equal(await button('Вкладка: Список покупок').count(), 0)
  await input.fill('Смета')
  await button('Новый сеанс').click()
  assert.equal(await input.inputValue(), '')
  await input.fill('Материалы')
  await project('Квартира').press('F2')
  assert.equal(await field.inputValue(), 'Квартира')
  await field.fill('Ремонт')
  await button('Сохранить').click()
  await project('Ремонт').waitFor()
  await search.fill('ПОКУП')
  await button('Список покупок').click()
  assert.equal(await input.inputValue(), 'Список покупок')
  assert.equal(await search.inputValue(), '')
  assert.equal(await button('Вкладка: Смета').count(), 0)
  await project('Ремонт').click()
  await button('Вкладка: Смета').click()
  assert.equal(await input.inputValue(), 'Смета')
  await page.reload()
  await button('Вкладка: Материалы').waitFor()
  assert.equal(await input.inputValue(), 'Смета')
  assert.equal(await button('Общая память').getAttribute('title'), 'Общая память')
  await button('Общая память').click()
  await page.getByRole('navigation', { name: 'Разделы памяти' }).getByRole('button',
    { name: 'Общая память', pressed: true }).waitFor()
  await button('Папка памяти').click()
  await button('Чат').click()

  const tab = button('Вкладка: Смета')
  const remove = page.getByRole('menuitem', { name: 'Удалить чат' })
  await tab.press('Shift+F10')
  await remove.click()
  assert.match(await page.getByRole('dialog').innerText(), /«Смета».*«Ремонт».*Общая память сохранится/)
  await button('Отмена').click()
  await tab.click({ button: 'right' })
  await remove.click()
  await button('Удалить').click()
  await tab.waitFor({ state: 'detached' })
  assert.equal(await input.inputValue(), 'Материалы')

  // Both the draft timer and the memory shortcut try to save. Keep the draft through both failures.
  await failNextWrite(page)
  await input.fill('Новый расчёт')
  await button('Повторить сохранение').waitFor()
  await failNextWrite(page)
  await button('Общая память').click()
  await page.getByRole('button', { name: 'Общая память', pressed: true }).waitFor()
  await button('Чат').click()
  assert.equal(await input.inputValue(), 'Новый расчёт')
  await button('Повторить сохранение').click()
  await page.reload()
  assert.equal(await input.inputValue(), 'Новый расчёт')
  assert.equal(await button('Смета').count(), 0)
  await button('Новый сеанс').click()
  await button('Новый сеанс').click()
  assert.equal(await page.locator('.history-item').count(), 3)
  await input.fill('Последний черновик')
  await button('Пустой сеанс').click()
  assert.equal(await input.inputValue(), '')
  assert.deepEqual(errors, [])
})

test('shared memory remains accessible when chat history cannot be read', async t => {
  const { page, button, errors } = await openProjects(t)
  await page.evaluate(() => {
    localStorage.setItem('simple-harness.dialogues.v3', 'invalid')
    localStorage.setItem('simple-harness.memory.user', 'Люблю кофе')
  })
  await page.reload()
  await page.getByText(/Не удалось прочитать историю/).waitFor()
  await button('Общая память').click()
  await button('Люблю кофе').waitFor()
  assert.equal(await page.evaluate(() => localStorage.getItem('simple-harness.dialogues.v3')), 'invalid')
  assert.deepEqual(errors, [])
})

for (const theme of ['dark', 'light']) test('deleting a project moves all its sessions safely in ' + theme, async t => {
  const projects = [{ id: 'a', name: 'Архив' }, { id: 'r', name: 'Ремонт' }, { id: 'personal', name: 'Личное' }]
  const session = (id, projectId, draft) => ({ id, projectId, draft, images: [], skill: 'auto', messages: [] })
  const history = { projects, current: 'plan', chats: [
    session('old', 'a', 'Договор'), session('cost', 'r', 'Смета'), session('home', 'personal', 'Покупки'),
    { ...session('plan', 'r', 'Уточнить размер'), temperature: 0.7,
      messages: [{ role: 'user', content: 'План' }, { role: 'assistant', content: 'Заменить кран' }] },
  ] }
  const { page, button, project, input, search, errors } = await openProjects(t, history, theme)
  const saved = () => page.evaluate(() => JSON.parse(localStorage.getItem('simple-harness.dialogues.v3')))
  const dialog = page.getByRole('dialog', { name: 'Удалить проект?', exact: true })
  const confirm = dialog.getByRole('button', { name: 'Удалить', exact: true })

  await project('Архив').hover()
  await button('Удалить проект «Архив»').click()
  const target = dialog.getByRole('combobox', { name: 'Перенести сеансы в проект' })
  assert.equal(await target.inputValue(), 'personal')
  await target.selectOption({ label: 'Ремонт' })
  await confirm.click()
  await button('Вкладка: Договор').waitFor()
  const moved = { ...history, projects: projects.slice(1),
    chats: history.chats.map(c => c.projectId === 'a' ? { ...c, projectId: 'r' } : c) }
  assert.deepEqual(await saved(), moved)
  assert.equal(await input.inputValue(), 'Уточнить размер')

  // Only one session matches. Confirming must move the entire project.
  await search.fill('кран')
  await project('Ремонт').press('Delete')
  assert.match(await dialog.innerText(), /«Ремонт»/)
  assert.match(await dialog.innerText(), /«Личное»/)
  assert.ok(await button('Отмена').evaluate(el => el === document.activeElement))
  await button('Отмена').click()
  assert.deepEqual(await saved(), moved)
  assert.equal(await search.inputValue(), 'кран')
  await project('Ремонт').hover()
  await button('Удалить проект «Ремонт»').click()
  await failNextWrite(page)
  await confirm.click()
  await dialog.getByRole('alert').waitFor()
  assert.deepEqual(await saved(), moved)
  assert.equal(await page.locator('.project-row.current .open-project').innerText(), 'Ремонт')
  await confirm.click()
  await dialog.waitFor({ state: 'hidden' })
  assert.equal(await search.inputValue(), '')
  assert.deepEqual(await saved(), { current: 'plan', projects: [projects[2]],
    chats: history.chats.map(c => ({ ...c, projectId: 'personal' })) })

  await page.reload()
  assert.equal(await input.inputValue(), 'Уточнить размер')
  assert.equal(await button('Вкладка: План').getAttribute('aria-current'), 'page')
  await page.getByText('Заменить кран', { exact: true }).waitFor()
  for (const name of ['Смета', 'Договор', 'Покупки']) await button('Вкладка: ' + name).waitFor()
  assert.ok(await button('Удалить проект «Личное»').isDisabled())
  await project('Личное').press('Delete')
  assert.equal(await dialog.count(), 0)
  assert.deepEqual(errors, [])
})
