import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

test('opt-in memory travels between one bot’s chats; edits, deletion and disabling win', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge',args:['--disable-gpu']})
  t.after(() => browser.close())
  const page = await browser.newPage()
  page.setDefaultTimeout(5000)
  const turns=[]
  let markDelayed
  const delayedReady = new Promise(resolve=>{markDelayed=resolve})
  await page.addInitScript(() => {
    localStorage.setItem('simple-harness.model.v1', JSON.stringify({server:'http://127.0.0.1:11434',model:'test'}))
    const key='simple-harness.dialogues.v2'
    if (localStorage.getItem(key)) return
    localStorage.setItem(key,JSON.stringify({current:'a',bots:['a','b'].map(id=>({
      id,name:id,title:'Бот '+id,description:'Цель '+id,memoryEnabled:false
    })), chats:[{id:'a',botId:'a',draft:'',images:[],skill:'auto',messages:[]}]}))
  })
  await page.route('**/__msa-dev/models',route=>{
    const {messages}=route.request().postDataJSON()
    if(messages[0].content.startsWith('Extract ')) {
      if(messages.at(-1).content.includes('Основной язык Rust')) { markDelayed(route); return }
      if(JSON.parse(messages.at(-1).content).message==='Я каждый день работаю в Emacs') {
        return route.fulfill({json:{data:{content:JSON.stringify({facts:[{target:'memory',text:'Работаю в Emacs',evidence:'Emacs'}]})}}})
      }
      return route.fulfill({json:{data:{content:'{"facts":[]}'}}})
    }
    turns.push(messages)
    return route.fulfill({json:{data:{content:'Ответ'}}})
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = name=>page.getByRole('button',{name,exact:true})
  const memory=async()=>{
    await button('Память').click()
    await page.getByRole('navigation',{name:'Разделы памяти'}).getByRole('button',{name:'Бот a'}).click()
  }
  const chat=()=>button('Чат').click()
  const toggle=page.getByRole('switch',{name:'Запоминать между чатами'})
  const input=page.getByLabel('Сообщение',{exact:true})
  const send=async text=>{
    await input.fill(text)
    await button('Отправить').click()
    await page.waitForFunction(()=>document.querySelector('textarea[aria-label="Сообщение"]')?.value==='')
  }
  await memory()
  assert.equal(await toggle.isChecked(),false)
  await toggle.check()
  await chat()
  await send('Меня зовут Павел')
  await memory()
  await button('Меня зовут Павел').waitFor()
  await button('Меня зовут Павел').click()
  await page.getByLabel('Факт',{exact:true}).fill('Пользователь — Павел Б.')
  await button('Сохранить факт').click()
  await chat()
  await button('Новый чат бота').click()
  await send('Кто я?')
  assert.match(turns.at(-1)[0].content,/Павел Б\./)
  await button('Бот b').click()
  await send('Кто я?')
  assert.doesNotMatch(turns.at(-1)[0].content,/Павел/)
  await memory()
  await button('Открыть источник').click()
  assert.equal(await button('Бот a').getAttribute('aria-current'),'page')
  await page.getByRole('log').getByText('Меня зовут Павел',{exact:false}).waitFor()
  await memory()
  await button('Пользователь — Павел Б.').click()
  await button('Удалить факт').click()
  await chat()
  await send('Запомни: наш редактор — Vim')
  await memory()
  await button('наш редактор — Vim').click()
  await button('Удалить факт').click()
  await chat()
  await send('Я каждый день работаю в Emacs')
  await memory()
  await button('Работаю в Emacs').click()
  await button('Удалить факт').click()
  await chat()
  await send('Основной язык Rust')
  const delayed=await Promise.race([delayedReady,new Promise((_,reject)=>setTimeout(()=>reject(Error('Нет запроса извлечения')),3500))])
  await memory()
  await toggle.uncheck()
  await delayed.fulfill({json:{data:{content:'{"facts":[{"target":"memory","text":"Основной язык Rust","evidence":"Rust"}]}'}}})
  await toggle.check()
  await page.getByText('Записей пока нет.',{exact:true}).waitFor()
  await page.reload()
  await memory()
  assert.equal(await toggle.isChecked(),true)
  await page.getByText('Записей пока нет.',{exact:true}).waitFor()
})
