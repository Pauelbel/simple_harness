import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

test('a nickname is saved before the reply, survives a failed request and can be changed or forgotten', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600}})
  page.setDefaultTimeout(5000)
  const turns = []
  let release
  const held = new Promise(resolve => { release = resolve })
  t.after(release)
  const key = 'simple-harness.memory.user'
  await page.addInitScript(key => {
    localStorage.setItem('simple-harness.model.v1', JSON.stringify({server:'http://127.0.0.1:11434', model:'test'}))
    if (!localStorage.getItem(key)) localStorage.setItem(key, 'Меня зовут Павел')
    localStorage.setItem('simple-harness.memory.session.fixture.user', 'Старая личная запись')
  }, key)
  await page.route('**/__msa-dev/models', async route => {
    turns.push(route.request().postDataJSON().messages)
    if (turns.length === 1) {
      await held
      return route.fulfill({ json:{error:'Сервер недоступен'} })
    }
    return route.fulfill({ json:{data:{content:'Ответ ' + turns.length}} })
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = name => page.getByRole('button', {name,exact:true})
  const input = page.getByRole('textbox',{name:'Сообщение',exact:true})
  const stored = () => page.evaluate(key => localStorage.getItem(key),key)
  async function submit(prompt) {
    const n = turns.length + 1
    await input.fill(prompt)
    await input.press('Enter')
    if (n > 1) await page.getByText('Ответ ' + n, {exact:true}).waitFor()
  }
  await submit('называй меня братишкой')
  await page.getByText('Память обновлена', {exact:true}).waitFor()
  assert.equal(await stored(), 'Меня зовут Павел\n\nНазывай меня братишкой')
  await button('Общая память').click()
  await button('Называй меня братишкой').waitFor()
  release()
  await button('Чат').click()
  await page.locator('.answer[aria-busy=true]').waitFor({state:'detached'})
  await page.reload()
  await button('Новый сеанс').click()
  await submit('Как ты будешь ко мне обращаться?')
  assert.match(turns.at(-1)[0].content, /Называй меня братишкой/)
  assert.doesNotMatch(JSON.stringify(turns.at(-1)), /Старая личная запись/)
  await submit('Зови меня братишкой')
  await page.getByText('Уже в памяти', {exact:true}).waitFor()
  await submit('Теперь называй меня капитаном')
  assert.equal(await stored(), 'Меня зовут Павел\n\nНазывай меня капитаном')
  assert.doesNotMatch(turns.at(-1)[0].content, /братишкой/)
  await submit('Забудь, как меня называть')
  assert.equal(await stored(), 'Меня зовут Павел')
  assert.doesNotMatch(turns.at(-1)[0].content, /капитаном/)
  assert.equal(turns.length, 5)
})

test('a mixed request saves the nickname locally and analyzes only the remaining work details', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600}})
  page.setDefaultTimeout(5000)
  await page.addInitScript(() => {
    localStorage.setItem('simple-harness.model.v1', JSON.stringify({server:'http://127.0.0.1:11434',model:'test'}))
  })
  const address = 'Называй меня братишкой'
  const work = 'Мой основной редактор для работы — Neovim.'
  const fact = {target:'memory', text:'Основной редактор — Neovim', evidence:'Neovim'}
  const turns = []
  const analyses = []
  let release
  const held = new Promise(resolve => { release = resolve })
  t.after(release)
  await page.route('**/__msa-dev/models', async route => {
    const {messages} = route.request().postDataJSON()
    if (messages[0].content.startsWith('Extract ')) {
      analyses.push(JSON.parse(messages.at(-1).content).message)
      const content = JSON.stringify({facts:[fact, fact]})
      return route.fulfill({json:{data:{content}}})
    }
    turns.push(messages)
    if (turns.length === 1) await held
    return route.fulfill({json:{data:{content:'Ответ ' + turns.length}}})
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const input = page.getByRole('textbox',{name:'Сообщение',exact:true})
  const stored = section => page.evaluate(id => localStorage.getItem('simple-harness.memory.' + id), section)
  const prompt = address + '. ' + work
  await input.fill(prompt)
  await input.press('Enter')
  await page.getByText('Память обновлена', {exact:true}).waitFor()
  assert.equal(await stored('user'), address)
  assert.equal(await stored('memory'), null)
  release()
  await page.waitForFunction(() => localStorage.getItem('simple-harness.memory.memory')?.includes('Neovim'))
  assert.equal(turns[0].at(-1).content, prompt)
  assert.deepEqual(analyses, [work])
  assert.equal(await stored('memory'), fact.text)
  await page.getByRole('button',{name:'Новый сеанс',exact:true}).click()
  const question = 'В каком редакторе я работаю?'
  await input.fill(question)
  await input.press('Enter')
  await page.getByText('Ответ 2',{exact:true}).waitFor()
  assert.deepEqual(turns[1].slice(1), [{role:'user', content:question}])
  assert.equal(turns[1][0].role, 'system')
  for (const text of [address, fact.text]) assert.equal(turns[1][0].content.split(text).length, 2, text)
})

test('late model extraction respects a manual correction, even across a chat switch', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600}})
  page.setDefaultTimeout(5000)
  await page.addInitScript(() => {
    localStorage.setItem('simple-harness.model.v1',JSON.stringify({server:'http://127.0.0.1:11434', model:'test'}))
    localStorage.setItem('simple-harness.memory.memory','Редактор — Vim')
  })
  let release
  const held = new Promise(resolve => { release = resolve })
  t.after(release)
  await page.route('**/__msa-dev/models', async route => {
    const {messages} = route.request().postDataJSON()
    if (messages[0].content.startsWith('Extract ')) {
      await held
      const fact = {target:'memory', previous:'Редактор — Vim', text:'Редактор — Zed', evidence:'Zed'}
      return route.fulfill({json:{data:{content:JSON.stringify(fact)}}})
    }
    return route.fulfill({json:{data:{content:'Готово'}}})
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = name => page.getByRole('button', {name,exact:true})
  const input = page.getByRole('textbox',{name:'Сообщение',exact:true})
  await input.fill('В команде мы перешли на Zed')
  await input.press('Enter')
  await page.getByText('Готово',{exact:true}).waitFor()
  await button('Новый сеанс').click()
  await button('Память').click()
  const analyzing = page.locator('.collection [role=status]')
  await analyzing.waitFor()
  await button('Редактор — Vim').click()
  await page.getByRole('dialog').getByRole('textbox').fill('Редактор — Emacs')
  await button('Сохранить').click()
  await button('Редактор — Emacs').waitFor()
  release()
  await analyzing.waitFor({state:'detached'})
  assert.equal(await page.evaluate(() => localStorage.getItem('simple-harness.memory.memory')), 'Редактор — Emacs')
})

async function pendingJournalEdit(t, {failWrite = false, conflict = false} = {}) {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600}})
  page.setDefaultTimeout(5000)
  const previous = 'Тираж журнала — 500 экземпляров, обложка матовая, формат A4.'
  const updated = 'Тираж журнала — 750 экземпляров, обложка матовая, формат A4.'
  const prompt = failWrite ? 'У нас тираж журнала — 750 экземпляров.' : 'Тираж журнала — 750 экземпляров.'
  const key = 'simple-harness.memory.memory'
  await page.addInitScript(({key, previous, failWrite}) => {
    localStorage.setItem('simple-harness.model.v1', JSON.stringify({server:'http://127.0.0.1:11434',model:'test'}))
    localStorage.setItem(key, previous)
    if (!failWrite) return
    const write = Storage.prototype.setItem
    Storage.prototype.setItem = function(id, value) {
      if (id === key) {
        window.rejectedWrite = value
        throw new DOMException('Нет места для записи', 'QuotaExceededError')
      }
      return write.call(this, id, value)
    }
  }, {key, previous, failWrite})
  const turns = []
  let release
  const held = new Promise(resolve => { release = resolve })
  t.after(release)
  const isAnalysis = req => req.url().endsWith('/__msa-dev/models') &&
    req.postDataJSON().messages?.[0].content.startsWith('Extract ')
  const checks = []
  await page.route('**/__msa-dev/models', async route => {
    if (isAnalysis(route.request())) {
      await held
      checks.push(route.request().postDataJSON().messages[0].content)
      if (conflict && checks.length === 1) {
        const content = JSON.stringify({facts:[{target:'memory',text:prompt,evidence:prompt}]})
        return route.fulfill({json:{data:{content}}})
      }
      const edits = [{from:'500 экземпляров', to:'750 экземпляров'}]
      const content = JSON.stringify({facts:[{target:'memory', previous, edits, evidence:prompt}]})
      return route.fulfill({json:{data:{content}}})
    }
    turns.push(route.request().postDataJSON().messages)
    return route.fulfill({json:{data:{content:'Ответ ' + turns.length}}})
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const notice = page.getByText('Память обновлена',{exact:true})
  const stored = () => page.evaluate(key => localStorage.getItem(key), key)
  async function sendInNewChat(text) {
    await page.getByRole('button',{name:'Новый сеанс',exact:true}).click()
    const input = page.getByRole('textbox',{name:'Сообщение',exact:true})
    await input.fill(text)
    await input.press('Enter')
  }
  const [request] = await Promise.all([page.waitForRequest(isAnalysis), sendInNewChat(prompt)])
  const data = JSON.parse(request.postDataJSON().messages.at(-1).content)
  assert.equal(data.message, prompt)
  assert.deepEqual(data.memory, [previous])
  assert.equal(await stored(), previous)
  assert.equal(await notice.count(), 0)
  release()
  return {page, notice, stored, previous, updated, sendInNewChat, turns, checks}
}

test('a journal correction in a fresh chat preserves other details and confirms the saved edit', async t => {
  const {page, notice, stored, updated, sendInNewChat, turns} = await pendingJournalEdit(t)
  await notice.waitFor()
  assert.equal(await stored(), updated)
  await page.getByText('Ответ 1',{exact:true}).waitFor()
  assert.ok(turns[0][0].content.includes(updated))
  assert.doesNotMatch(turns[0][0].content,/500 экземпляров/)
  const question = 'Что известно о журнале?'
  await sendInNewChat(question)
  await page.getByText('Ответ 2',{exact:true}).waitFor()
  const [system, ...messages] = turns[1]
  assert.deepEqual(messages, [{role:'user', content:question}])
  assert.equal(system.role, 'system')
  assert.equal(system.content.split(updated).length, 2)
  assert.doesNotMatch(system.content, /500 экземпляров/)
})

test('a rejected journal correction keeps the old entry without a success notice', async t => {
  const {page, notice, stored, previous, updated, turns} = await pendingJournalEdit(t, {failWrite:true})
  await page.waitForFunction(() => window.rejectedWrite)
  assert.equal(await page.evaluate(() => window.rejectedWrite), updated)
  assert.equal(await stored(), previous)
  assert.equal(await notice.count(), 0)
  await page.getByText(/Память не обновилась/).waitFor()
  await page.getByText('Ответ 1',{exact:true}).waitFor()
  assert.match(turns[0][0].content,/запись не удалась/i)
})

test('a proposed second version is checked again before the app commits a replacement', async t => {
  const {notice, stored, updated, checks} = await pendingJournalEdit(t, {conflict:true})
  await notice.waitFor()
  assert.equal(checks.length,2)
  assert.notEqual(checks[0],checks[1])
  assert.equal(await stored(),updated)
})

test('one memory crosses chats and projects while transcripts stay separate and failed saves can be retried', async t => {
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
  await page.getByText('Память обновлена', {exact:true}).waitFor()
  assert.match(await send('Запомни, что комната синяя'), /Меня зовут Егор/)
  assert.match(await send('Запомни для всех: дни встреч по средам'), /комната синяя/)
  await page.getByText('Память обновлена', {exact:true}).waitFor()
  await button('Новый сеанс').click()
  const second = await send('Что известно?')
  assert.match(second,/дни встреч по средам/)
  assert.match(second, /Меня зовут Егор/)
  assert.match(second, /комната синяя/)
  assert.doesNotMatch(JSON.stringify(turns.at(-1).slice(1)), /Егор|синяя/)
  await button('Новый проект').click()
  await page.getByLabel('Название проекта', {exact:true}).fill('Второй проект')
  await button('Создать').click()
  await page.reload()
  assert.match(await send('Дни встреч?'), /дни встреч по средам/)
  assert.match(turns.at(-1)[0].content, /Меня зовут Егор/)
  assert.doesNotMatch(JSON.stringify(turns.at(-1).slice(1)),/Егор|синяя|Что известно/)
  await button('Проект «Личное»').click()
  await button('Меня зовут Егор').click()
  await button('Общая память').click()
  await button('комната синяя').waitFor()
  await button('дни встреч по средам').waitFor()
  assert.equal(await button('Память сеанса').count(),0)
  assert.equal(await page.evaluate(() => Object.keys(localStorage).some(key => key.includes('memory.session.'))),false)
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
