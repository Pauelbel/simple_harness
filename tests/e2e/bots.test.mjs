import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

test('two bots, four chats, scoped history, editable settings and restart', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600}})
  page.setDefaultTimeout(5000)
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = name => page.getByRole('button',{name,exact:true})
  const draft = page.getByRole('textbox',{name:'Сообщение',exact:true})
  const bot = page.getByRole('combobox',{name:'Бот',exact:true})
  const history = page.locator('.history-list')
  assert.equal(await bot.locator('option').allTextContents().then(x=>x.join()), 'Нет ботов')
  await page.getByRole('heading',{name:'Создайте первого бота'}).waitFor()
  async function create(letter) {
    await button('Новый бот').click()
    const modal = page.getByRole('dialog',{name:'Новый бот',exact:true})
    const gaps = await modal.evaluate(el => {
      const bounds = el.getBoundingClientRect()
      const style = getComputedStyle(el)
      const edge = bounds.right - parseFloat(style.paddingRight) - parseFloat(style.borderRightWidth)
      return [...el.querySelectorAll('input, textarea, button[type=submit]')]
        .map(control => Math.abs(edge - control.getBoundingClientRect().right))
    })
    assert.ok(gaps.length === 4 && gaps.every(gap=>gap<=2), JSON.stringify(gaps))
    if (letter === 'A' && process.env.HARNESS_FORM_SCREENSHOT) await modal.screenshot({path:process.env.HARNESS_FORM_SCREENSHOT})
    await page.getByLabel('Имя',{exact:true}).fill(letter)
    await page.getByLabel('Заголовок',{exact:true}).fill('Бот ' + letter)
    await page.getByLabel('Описание',{exact:true}).fill('Описание ' + letter)
    await button('Создать бота').click()
    await draft.fill(letter + ' первый')
    await button('Новый диалог').click()
    await draft.fill(letter + ' второй')
  }
  await create('A')
  await create('B')
  assert.equal(await history.locator('.open-chat').count(),2)
  assert.equal(await history.getByRole('button',{name:'A первый',exact:true}).count(),0)
  await button('Вкладка: A первый').click()
  assert.equal(await bot.locator('option:checked').textContent(),'Бот A')
  assert.equal(await draft.inputValue(),'A первый')
  await button('Настройки бота').click()
  await page.getByLabel('Заголовок',{exact:true}).fill('QA помощник')
  await button('Сохранить бота').click()
  await page.reload()
  await draft.waitFor()
  assert.equal(await draft.inputValue(),'A первый')
  assert.equal(await bot.locator('option:checked').textContent(),'QA помощник')
  assert.equal(await history.locator('.open-chat').count(),2)
  await bot.selectOption({label:'Бот B'})
  assert.equal(await draft.inputValue(),'B второй')
  await button('B первый').click()
  assert.equal(await draft.inputValue(),'B первый')
  assert.equal(await page.locator('.workspace').evaluate(el=>el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight),true)
  const snapshot = await page.evaluate(() => JSON.parse(localStorage.getItem('simple-harness.dialogues.v2')))
  assert.equal(snapshot.chats.length,4)
  assert.ok(snapshot.bots.every(b=>!b.memoryEnabled))
  assert.deepEqual(errors,[])
  if (process.env.HARNESS_BOTS_SCREENSHOT) {
    await page.setViewportSize({width:1220,height:780})
    await page.getByRole('switch',{name:'Тёмная тема'}).count().then(async n => {
      if (n) await page.getByRole('switch',{name:'Тёмная тема'}).click()
    })
    await page.screenshot({path:process.env.HARNESS_BOTS_SCREENSHOT})
  }
})