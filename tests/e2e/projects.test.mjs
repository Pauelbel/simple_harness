import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

test('projects group sessions, preserve drafts and keep tabs in the selected project', async t => {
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
  const field = page.getByRole('textbox', { name: 'Название проекта' })
  const search = page.getByRole('searchbox', { name: 'Поиск по чатам' })

  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await project('Личное').waitFor()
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
  await button('Память сеанса').click()
  await page.getByRole('navigation', { name: 'Разделы памяти' }).getByRole('button',
    { name: 'Память сеанса', pressed: true }).waitFor()
  await button('Чат').click()

  const tab = button('Вкладка: Смета')
  const remove = page.getByRole('menuitem', { name: 'Удалить чат' })
  await tab.press('Shift+F10')
  await remove.click()
  assert.match(await page.getByRole('dialog').innerText(), /«Смета».*«Ремонт».*Файлы памяти останутся на диске/)
  await button('Отмена').click()
  await tab.click({ button: 'right' })
  await remove.click()
  await button('Удалить').click()
  await tab.waitFor({ state: 'detached' })
  assert.equal(await input.inputValue(), 'Материалы')

  // Fail one write on the disposable browser profile. Retrying must preserve the draft.
  await page.evaluate(() => {
    const original = Storage.prototype.setItem
    Storage.prototype.setItem = function (key, value) {
      if (key === 'simple-harness.dialogues.v3') {
        Storage.prototype.setItem = original
        throw new DOMException('Synthetic failure', 'QuotaExceededError')
      }
      return original.call(this, key, value)
    }
  })
  await input.fill('Новый расчёт')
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
