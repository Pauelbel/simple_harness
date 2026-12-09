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
  const page = await browser.newPage({viewport:{width:900,height:600}})
  page.setDefaultTimeout(5000)
  const turns=[]
  const template=['Порядок ревью','1. Цель','2. Изменения','3. Проверки', 'Примечание: ' + 'детали '.repeat(95)].join('\n').trim()
  const recall='Сохрани для будущих ревью тот порядок, о котором мы говорили'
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
    const {messages,temperature}=route.request().postDataJSON()
    if (temperature!==undefined && ![0.2,0.7,1].includes(temperature)) {
      return route.fulfill({status:400,json:{error:'Недопустимая температура модели'}})
    }
    if(messages[0].content.startsWith('Select relevant memory IDs')) {
      const {query,candidates}=JSON.parse(messages[1].content)
      const ids=['Подготовь замечания к патчу','Как оформить ревью?','Оформи дефект'].includes(query)
        ? candidates.map(e=>e.id) : []
      return route.fulfill({json:{data:{content:JSON.stringify({ids})}}})
    }
    if(messages[0].content.startsWith('Extract ')) {
      const payload=JSON.parse(messages.at(-1).content)
      if (payload.message==='Начнём отчёт с поля «Среда».') {
        return route.fulfill({json:{data:{content:JSON.stringify({copies:[{source:'current',start:'Среда',end:'Среда',evidence:'Начнём отчёт'}]})}}})
      }
      if (payload.message==='Следом идут «Шаги».') {
        const old=payload.saved.find(row=>row.text==='Среда')
        const parts=[{saved:old?.id},{source:'current',start:'Шаги',end:'Шаги'}]
        return route.fulfill({json:{data:{content:JSON.stringify({copies:[{evidence:'Следом идут',replaces:old?.id,parts}]})}}})
      }
      if(payload.message===recall) {
        const source=payload.context.findIndex(row=>row.role==='user' && row.content===template)
        return route.fulfill({json:{data:{content:JSON.stringify({copies:[{source,evidence:'для будущих ревью'}]})}}})
      }
      if(payload.message==='Теперь в ревью нужны только выводы') {
        return route.fulfill({json:{data:{content:JSON.stringify({facts:[{target:'memory',text:'В ревью нужны только выводы',evidence:'нужны только выводы',replaces:payload.saved?.find(e=>e.text.startsWith('Порядок ревью'))?.id}]})}}})
      }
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
    await page.waitForFunction(()=>document.querySelector('textarea[aria-label="Сообщение"]')?.value==='' &&
      !!document.querySelector('button[aria-label="Отправить"]'))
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
  await send(template)
  await send('Проверь одну опечатку в этом сообщении')
  await send(recall)
  await button('Новый чат бота').click()
  await send('Подготовь замечания к патчу')
  assert.ok(turns.at(-1)[0].content.includes(template))
  await button('Новый чат бота').click()
  await send('Сколько минут в часе?')
  assert.ok(!turns.at(-1)[0].content.includes(template))
  await memory()
  await page.getByRole('button',{name:/^Порядок ревью/}).click()
  const field=page.getByLabel('Факт',{exact:true})
  assert.equal(await field.inputValue(),template)
  assert.equal(await field.evaluate(el=>getComputedStyle(el).resize),'none')
  await field.fill('Строка шаблона\n'.repeat(600))
  assert.ok(await field.evaluate(el=>el.scrollHeight>el.clientHeight && el.clientHeight>=150 && el.clientWidth>=400))
  assert.ok(await button('Сохранить факт').evaluate(el=>el.getBoundingClientRect().bottom<=innerHeight))
  assert.ok(await page.getByRole('dialog').evaluate(el=>el.scrollHeight<=el.clientHeight+1 && el.scrollWidth<=el.clientWidth+1))
  await button('Отмена').click()
  await button('Настройки').click()
  await page.getByRole('switch',{name:'Тёмная тема'}).click()
  await memory()
  await page.getByRole('button',{name:/^Порядок ревью/}).click()
  assert.equal(await field.inputValue(),template)
  await field.fill('Длинная строка '.repeat(600))
  assert.ok(await field.evaluate(el=>el.scrollHeight>el.clientHeight && el.scrollWidth<=el.clientWidth+1))
  assert.ok(await button('Сохранить факт').evaluate(el=>el.getBoundingClientRect().bottom<=innerHeight))
  await button('Отмена').click()
  await chat()
  await send('Теперь в ревью нужны только выводы')
  await button('Новый чат бота').click()
  await send('Как оформить ревью?')
  assert.match(turns.at(-1)[0].content,/В ревью нужны только выводы/)
  assert.ok(!turns.at(-1)[0].content.includes(template))
  await memory()
  await button('В ревью нужны только выводы').click()
  await button('Удалить факт').click()
  await chat()
  await send('Начнём отчёт с поля «Среда».')
  await send('Следом идут «Шаги».')
  await button('Новый чат бота').click()
  await send('Оформи дефект')
  assert.ok(turns.at(-1)[0].content.includes('Среда\nШаги'))
  await memory()
  await button('Среда Шаги').click()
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
