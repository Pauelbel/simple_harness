import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

test('only shared facts cross sessions, reopening and changing projects; failed answer saves can be retried', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600}})
  page.setDefaultTimeout(5000)
  const turns = []
  const errors = []
  page.on('pageerror', e=>errors.push(e.message))
  await page.addInitScript(() => {
    localStorage.setItem('simple-harness.model.v1',JSON.stringify({server:'http://127.0.0.1:11434',model:'test'}))
  })
  await page.route('**/__msa-dev/models', async route => {
    const { messages } = route.request().postDataJSON()
    turns.push(messages)
    return route.fulfill({json:{data:{content:'Получено ' + turns.length}}})
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = name => page.getByRole('button', {name,exact:true})
  const input = page.getByRole('textbox',{name:'Сообщение',exact:true})
  async function send(text) {
    const number = turns.length + 1
    await input.fill(text)
    await input.press('Enter')
    await page.getByText('Получено ' + number, {exact:true}).waitFor()
    return turns.at(-1)[0].content
  }
  await send('Меня зовут Егор')
  await page.getByText('Память сеанса обновлена', {exact:true}).waitFor()
  assert.match(await send('Запомни, что комната синяя'), /Меня зовут Егор/)
  assert.match(await send('Запомни для всех: дни встреч по средам'), /комната синяя/)
  await page.getByText('Общая память обновлена', {exact:true}).waitFor()
  await button('Новый сеанс').click()
  const second = await send('Что известно?')
  assert.match(second,/дни встреч по средам/)
  assert.doesNotMatch(JSON.stringify(turns.at(-1)), /Егор|синяя/)
  await button('Новый проект').click()
  await page.getByLabel('Название проекта', {exact:true}).fill('Второй проект')
  await button('Создать').click()
  await page.reload()
  assert.match(await send('Дни встреч?'), /дни встреч по средам/)
  assert.doesNotMatch(JSON.stringify(turns.at(-1)),/Егор|синяя|Что известно/)
  await button('Проект «Личное»').click()
  await button('Меня зовут Егор').click()
  await button('Память сеанса').click()
  await button('комната синяя').waitFor()
  assert.equal(await button('дни встреч по средам').count(),0)
  await button('Общая память').click()
  await button('дни встреч по средам').waitFor()
  assert.equal(await button('комната синяя').count(),0)
  await button('Чат').click()
  await page.evaluate(() => {
    const write=Storage.prototype.setItem
    Storage.prototype.setItem=function(key,value) {
      if (key==='simple-harness.dialogues.v3' && value.includes('Получено 6')) {
        Storage.prototype.setItem=write
        throw new DOMException('test', 'QuotaExceededError')
      }
      return write.call(this,key,value)
    }
  })
  assert.match(await send('Всё на месте?'),/комната синяя/)
  await button('Повторить сохранение').click()
  await page.reload()
  await page.getByText('Получено 6',{exact:true}).waitFor()
  assert.equal(turns.length,6)
  assert.deepEqual(errors,[])
})
