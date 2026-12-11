import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

test('stopping one bot does not stop another; errors and interruption are not replayed', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage()
  page.setDefaultTimeout(5000)
  const requests = new Map()
  await page.addInitScript(() => {
    localStorage.setItem('simple-harness.model.v1', JSON.stringify({server:'http://127.0.0.1:11434',model:'test'}))
    const key = 'simple-harness.dialogues.v2'
    if (localStorage.getItem(key)) return
    localStorage.setItem(key,JSON.stringify({
      bots:['A','B'].map(id=>({id,name:id,title:'Бот '+id,description:'Назначение '+id,memoryEnabled:false})),
      chats:['A','B'].map(id=>({id,botId:id,draft:'',images:[],skill:'auto',messages:[{role:'user',content:'История '+id}]})),
      current:'A',
    }))
  })
  await page.route('**/__msa-dev/models', route => {
    const {messages} = route.request().postDataJSON()
    requests.set(messages.at(-1).content,{route,messages})
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = name => page.getByRole('button',{name,exact:true})
  const pickBot = id => button('Бот '+id).click()
  const input = page.getByRole('textbox',{name:'Сообщение',exact:true})
  const send = async text => {
    await input.fill(text)
    await Promise.all([page.waitForRequest('**/__msa-dev/models'),button('Отправить').click()])
    await button('Остановить ответ').waitFor()
  }
  await send('Тест A')
  await pickBot('B')
  await send('Тест B')
  assert.match(JSON.stringify(requests.get('Тест B').messages),/Назначение B/)
  assert.doesNotMatch(JSON.stringify(requests.get('Тест B').messages),/История A|Назначение A/)
  await pickBot('A')
  await button('Остановить ответ').click()
  await page.getByRole('status').filter({hasText:'Ответ остановлен.'}).waitFor()
  assert.equal(await input.inputValue(),'Тест A')
  await pickBot('B')
  await requests.get('Тест B').route.fulfill({json:{data:{content:'Ответ только B'}}})
  await page.getByText('Ответ только B',{exact:true}).waitFor()
  await pickBot('A')
  assert.equal(await page.getByText('Ответ только B',{exact:true}).count(),0)
  await send('Ошибка')
  await requests.get('Ошибка').route.fulfill({status:503,json:{error:'Модель недоступна'}})
  await page.getByRole('status').filter({hasText:'Модель недоступна'}).waitFor()
  assert.equal(await input.inputValue(),'Ошибка')
  await send('Перезапуск')
  await page.reload()
  await page.getByRole('status').filter({hasText:'Ответ прерван при выходе'}).waitFor()
  assert.equal(await input.inputValue(),'Перезапуск')
  assert.equal(requests.size,4)
})

test('a pinned goal survives reload, stays in one chat and can be cleared; recall uses that bot’s history', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600}})
  page.setDefaultTimeout(5000)
  await page.addInitScript(() => {
    localStorage.setItem('simple-harness.model.v1', JSON.stringify({server:'http://127.0.0.1:11434',model:'test'}))
    const key = 'simple-harness.dialogues.v2'
    if (localStorage.getItem(key)) return
    const chat = (id,botId,content) => ({id,botId,draft:'',images:[],skill:'auto',messages:content ? [{role:'user',content}] : []})
    localStorage.setItem(key,JSON.stringify({
      bots:['A','B'].map(id=>({id,name:id,title:'Бот '+id,description:'Описание '+id,memoryEnabled:true})),
      chats:[chat('here','A',''),chat('old','A','Бюджет сметы 42'),chat('hidden','B','Бюджет сметы 999')],
      current:'here',
    }))
  })
  const requests = []
  await page.route('**/__msa-dev/models', async route => {
    const {messages} = route.request().postDataJSON()
    requests.push(messages)
    await route.fulfill({json:{data:{content:'Ответ модели'}}})
  })
  const input = page.getByRole('textbox',{name:'Сообщение',exact:true})
  async function send(text) {
    await input.fill(text)
    const reply = page.waitForRequest(r=>r.url().endsWith('/__msa-dev/models') && r.postDataJSON().messages.at(-1).content.startsWith(text))
    await page.getByRole('button',{name:'Отправить',exact:true}).click()
    await reply
    await page.waitForFunction(text=>{
      const {chats} = JSON.parse(localStorage.getItem('simple-harness.dialogues.v2'))
      return chats.find(chat=>chat.id==='here').messages.some(row=>row.content===text)
    },text)
  }
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await send('/цель Подготовить смету')
  await page.reload()
  await send('/вспомни Бюджет')
  const recall = requests.find(rows=>rows.at(-1).content.startsWith('/вспомни'))
  assert.match(recall[0].content,/закрепил цель этого чата: Подготовить смету/)
  assert.match(recall.at(-1).content,/Бюджет сметы 42/)
  assert.doesNotMatch(JSON.stringify(recall),/999/)
  await page.getByText('Цель чата',{exact:true}).click()
  await page.getByRole('button',{name:'Снять цель'}).click()
  await send('Другая задача')
  assert.doesNotMatch(requests.find(rows=>rows.at(-1).content==='Другая задача')[0].content,/закрепил цель/)
})
