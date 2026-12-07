import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

test('built-in chat, skills, automatic shared memory and separate reasoning at 900×600', async t => {
  const server = await preview({ preview: { host: '127.0.0.1', port: 0 } })
  t.after(() => server.close())
  const browser = await chromium.launch({ channel: 'msedge' })
  t.after(() => browser.close())
  const page = await browser.newPage({ viewport: { width: 900, height: 600 } })
  page.setDefaultTimeout(5000)
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  const turns = []
  const observations = []
  await page.route('**/__msa-dev/models', route => {
    const {action, messages} = route.request().postDataJSON()
    if (action === 'list') return route.fulfill({json:{data:['small','large']}})
    if (messages[0].content.startsWith('Extract ')) {
      const { message } = JSON.parse(messages.at(-1).content)
      observations.push(message)
      const fact = {
        'Меня зовут Павел': {text:'Меня зовут Павел'},
        'Отвечай кратко': {text:'Краткие ответы'},
        'Теперь я предпочитаю детали': {text:'Подробные ответы', previous:'Краткие ответы'},
        'Забудь про подробные ответы': {text:'', previous:'Подробные ответы'},
      }[message] ?? {text:'Ложная запись', evidence:'В сообщении такого нет'}
      return route.fulfill({json:{data:{content:JSON.stringify({target:'user', evidence:message, ...fact})}}})
    }
    turns.push(messages)
    return route.fulfill({json:{data: turns.length === 1
      ? {content:'Привет!', reasoning:'Проверка модели'} : {content:'Готово'}}})
  })
  const button = name => page.getByRole('button', {name, exact:true})
  const input = page.getByRole('textbox', {name:'Сообщение', exact:true})
  const send = async prompt => {
    await input.fill(prompt)
    await input.press('Enter')
    await page.locator('.answer').last().waitFor()
    await page.waitForFunction(() => {
      const field = document.querySelector('textarea[aria-label="Сообщение"]')
      return field && !field.readOnly && !field.value
    })
  }
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await input.waitFor()
  assert.equal(await page.getByText('Использовать память').count(), 0)
  await button('Выбрать модель').click()
  await button('Найти модели').click()
  await page.getByRole('combobox', {name:'Модель',exact:true}).selectOption('large')
  await button('Готово').click()
  await button('large').click()
  await page.getByRole('combobox', {name:'Модель',exact:true}).selectOption('small', {timeout:2000})
  await button('Готово').click()
  await button('small').waitFor()
  await button('Навыки').click()
  await button('Новый навык').click()
  await page.getByLabel('Название', {exact:true}).fill('Редактор')
  await page.getByLabel('Инструкция', {exact:true}).fill('Исправляй опечатки.')
  await button('Сохранить').click()
  await button('Чат').click()
  await page.getByLabel('Навык', {exact:true}).selectOption({label:'Редактор'})
  await send('Меня зовут Павел')
  assert.ok(turns[0].some(row => row.content.includes('Исправляй опечатки.')))
  const details = page.locator('.answer details')
  assert.equal(await details.evaluate(el => el.open), false)
  await page.getByText('Ход рассуждений', {exact:true}).click()
  await page.getByText('Проверка модели', {exact:true}).waitFor()
  await button('Память').click()
  await page.locator('.collection').getByText('Меня зовут Павел', {exact:true}).waitFor()
  await button('Чат').click()
  await send('Продолжим')
  assert.equal(turns[1].some(row => row.content.includes('Проверка модели')), false)
  assert.ok(turns[1].some(row => row.role === 'system' && row.content.includes('Меня зовут Павел')))
  assert.equal(await details.count(), 1)
  await button('Новый диалог').click()
  await send('Как меня зовут?')
  assert.ok(turns[2].some(row => row.role === 'system' && row.content.includes('Меня зовут Павел')))
  const showFacts = async () => {
    await button('Память').click()
    return page.locator('.collection-row')
  }
  await send('Отвечай кратко')
  await (await showFacts()).filter({hasText:'Краткие ответы'}).waitFor()
  await button('Чат').click()
  await send('Теперь я предпочитаю детали')
  await (await showFacts()).filter({hasText:'Подробные ответы'}).waitFor()
  assert.equal(await page.getByText('Краткие ответы', {exact:true}).count(), 0)
  await button('Чат').click()
  await send('Забудь про подробные ответы')
  await (await showFacts()).filter({hasText:'Подробные ответы'}).waitFor({state:'detached'})
  await button('Чат').click()
  await send('Мой пароль: sample123')
  await send('Я люблю прогулки')
  await button('Новый диалог').click()
  await send('Продолжим')
  assert.ok(!observations.some(text => text.includes('sample123')))
  assert.ok(observations.includes('Я люблю прогулки'))
  assert.ok(!turns.at(-1).some(row => /Ложная запись|подробные ответы|sample123/iu.test(row.content)))
  await send('Кратко перескажи текст о поездке')
  assert.ok(turns.at(-1).some(row => row.role === 'system' && row.content.includes('Сформулируй главную мысль')))
  await send('Исправь ошибки в этом предложении')
  assert.ok(turns.at(-1).some(row => row.role === 'system' && row.content.includes('Исправь орфографию')))
  await page.reload()
  await button('Меня зовут Павел').click()
  await details.waitFor()
  await button('Настройки').click()
  assert.equal(await button('Плагины').count(), 0)
  await page.getByRole('switch', {name:'Тёмная тема'}).click()
  await button('Чат').click()
  assert.ok(await page.locator('.workspace').evaluate(el => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight))
  assert.deepEqual(errors, [])
})

test('example skills work on first run, respect user edits and fit beside a compact rail', async t => {
  const server = await preview({ preview: { host: '127.0.0.1', port: 0 } })
  t.after(() => server.close())
  const browser = await chromium.launch({ channel: 'msedge' })
  t.after(() => browser.close())
  const page = await browser.newPage()
  page.setDefaultTimeout(4000)
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = name => page.getByRole('button', { name, exact:true })
  const rail = page.getByRole('navigation', { name:'Разделы приложения' })
  const select = page.getByLabel('Навык', {exact:true})
  await button('Чат').waitFor()
  for (const width of [900, 1220]) {
    await page.setViewportSize({width, height:600})
    const layout = await rail.evaluate(el => {
      const buttons = [...el.querySelectorAll('button')]
      return { width: el.parentElement.offsetWidth, step: buttons[1].offsetTop - buttons[0].offsetTop,
        fits:buttons.every(b => b.scrollWidth <= b.clientWidth && b.scrollHeight <= b.clientHeight) }
    })
    assert.ok(layout.width <= 68 && layout.step <= 50 && layout.fits, JSON.stringify(layout))
  }
  assert.deepEqual(await select.locator('option').allTextContents(), ['Навыки · Авто', 'Без навыка', 'Краткий итог', 'Правка текста'])
  await button('Навыки').click()
  const row = text => page.locator('.collection-row').filter({hasText:text})
  await row('Правка текста').click()
  await page.getByLabel('Название', {exact:true}).fill('Моя правка')
  await button('Сохранить').click()
  await row('Краткий итог').click()
  await button('Удалить').click()
  await button('Удалить навык').click()
  await page.reload()
  await button('Навыки').click()
  await row('Моя правка').waitFor()
  assert.equal(await page.locator('.collection-row').count(),1)
  await row('Моя правка').click()
  await button('Удалить').click()
  await button('Удалить навык').click()
  await page.reload()
  await button('Создать навык').click()
  await page.getByLabel('Название', {exact:true}).waitFor()
})

test('OpenAI-compatible configuration accepts a manual model, protects the key and rejects remote HTTP', async t => {
  const server = await preview({ preview: { host:'127.0.0.1', port:0 } })
  t.after(() => server.close())
  const browser = await chromium.launch({ channel:'msedge' })
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900, height:600}})
  page.setDefaultTimeout(3500)
  const button = name => page.getByRole('button', {name,exact:true})
  const requests = []
  await page.route('**/__msa-dev/models', route => {
    requests.push(route.request().postDataJSON())
    return route.fulfill({json:{data:'Готово'}})
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await button('Выбрать модель').click()
  await button('OpenAI-совместимый').click()
  const url = page.getByLabel('Адрес сервера', {exact:true})
  const key = page.getByLabel('Ключ API', {exact:true})
  const model = page.getByLabel('Имя модели', {exact:true})
  await url.fill('http://remote.invalid/v1')
  await model.fill('test/model')
  await button('Готово').click()
  await page.getByRole('alert').filter({hasText:'HTTPS'}).waitFor()
  assert.equal(requests.length,0)
  await url.fill('https://remote.invalid/api/v1')
  await key.fill('demo-key-do-not-store')
  await url.fill('http://localhost:1234/v1')
  assert.equal(await key.inputValue(),'')
  await model.fill('test/model')
  await button('Проверить ответ').click()
  await page.getByText('Модель ответила: Готово').waitFor()
  assert.equal(requests[0].model,'test/model')
  await key.fill('demo-key-do-not-store')
  await button('Готово').click()
  await page.getByRole('alert').filter({ hasText:'Windows' }).waitFor()
  await key.fill('')
  await button('Готово').click()
  await button('test/model').waitFor()
  assert.equal(await page.evaluate(()=>JSON.stringify(localStorage).includes('demo-key-do-not-store')), false)
  await page.reload()
  await button('test/model').click()
  await model.waitFor()
  assert.equal(await key.inputValue(),'')
  assert.equal(await model.inputValue(),'test/model')
  assert.equal(requests.length,1)
})

test('chat temperature follows the dialogue, including old chats, and never affects memory', async t => {
  const server = await preview({ preview: { host: '127.0.0.1', port: 0 } })
  t.after(() => server.close())
  const browser = await chromium.launch({ channel: 'msedge' })
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900, height:600}})
  page.setDefaultTimeout(5000)
  const turns = [], memory = []
  await page.route('**/__msa-dev/models', route => {
    const body = route.request().postDataJSON()
    const extracting = body.messages[0].content.startsWith('Extract ')
    if (extracting) memory.push(body)
    else turns.push(body)
    return route.fulfill({json:{data:{content:extracting ? '{}' : 'Ответ'}}})
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await page.evaluate(() => {
    localStorage.setItem('simple-harness.model.v1', JSON.stringify({server:'http://127.0.0.1:11434', model:'long-model-name-'.repeat(7)}))
    localStorage.setItem('simple-harness.dialogues.v1', JSON.stringify({current:'old', chats:[
      {id:'old', draft:'Старый диалог', messages:[], images:[], skill:'auto'},
    ]}))
  })
  await page.reload()
  const selector = page.getByRole('combobox', {name:'Температура', exact:true})
  const button = name => page.getByRole('button', {name, exact:true})
  const input = page.getByRole('textbox', {name:'Сообщение', exact:true})
  await selector.waitFor()
  assert.deepEqual(await selector.locator('option').allTextContents(), ['Отключить','Низкий','Средний','Высокий'])
  const level = () => selector.locator('option:checked').textContent()
  assert.equal(await level(), 'Отключить')
  const fits = async () => assert.ok(await page.locator('.composer-actions').evaluate(el => {
    const send = el.querySelector('.send')
    return el.scrollWidth <= el.clientWidth && el.clientHeight <= send.offsetHeight + 2
  }))
  await fits()
  async function send(text, expected) {
    await input.fill(text)
    await input.press('Enter')
    await page.waitForFunction(() => !document.querySelector('textarea[aria-label="Сообщение"]').value &&
      !document.querySelector('.answer[aria-busy="true"]'))
    if (expected === undefined) assert.ok(!Object.hasOwn(turns.at(-1), 'temperature'))
    else assert.equal(turns.at(-1).temperature, expected)
  }
  await send('Старый диалог')
  await selector.selectOption({label:'Низкий'})
  await send('Точнее', 0.2)
  await selector.selectOption({label:'Средний'})
  await send('Ещё один пример', 0.7)
  await selector.selectOption({label:'Высокий'})
  await send('Я люблю прогулки', 1)
  await button('Новый диалог').click()
  assert.equal(await level(), 'Отключить')
  await send('Другой диалог')
  assert.ok(memory.some(body => JSON.parse(body.messages.at(-1).content).message === 'Я люблю прогулки'))
  assert.ok(memory.every(body => !Object.hasOwn(body,'temperature')))
  await button('Старый диалог').click()
  await page.reload()
  assert.equal(await level(), 'Высокий')
  await button('Настройки').click()
  await page.getByRole('switch',{name:'Тёмная тема'}).click()
  await button('Чат').click()
  await fits()
  await selector.focus()
  await selector.press('Home')
  assert.equal(await level(), 'Отключить')
  await send('Без параметра')
  assert.equal(turns.length,6)
})

test('memory learns from context without trigger words, shows confirmed saves and survives reload', async t => {
  const server = await preview({preview:{host:'127.0.0.1', port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600}})
  page.setDefaultTimeout(4000)
  const turns = [], analyses = []
  await page.route('**/__msa-dev/models', route => {
    const {messages} = route.request().postDataJSON()
    if (messages[0].content.startsWith('Extract ')) {
      const data = JSON.parse(messages.at(-1).content)
      analyses.push(data)
      const knowsQuestion = data.context?.at(-1)?.content === 'Какой редактор используете?'
      const facts = data.message === 'Neovim' && knowsQuestion ? [
        {target:'memory',text:'Редактор кода — Neovim',evidence:'Neovim'},
        {target:'user',text:'Работает в Лондоне',evidence:'Лондон'},
      ] : data.message === 'Тёмная тема. Основной язык — Rust.' ? [
        {target:'user',text:'Предпочитает тёмную тему',evidence:'Тёмная тема'},
        {target:'memory',text:'Основной язык — Rust',evidence:'Основной язык — Rust'},
      ] : []
      return route.fulfill({json:{data:{content:JSON.stringify({facts})}}})
    }
    turns.push(messages)
    const content = messages.at(-1).content === 'Обсудим инструменты' ? 'Какой редактор используете?' : 'Готово'
    return route.fulfill({json:{data:{content,reasoning:'Скрытая часть ответа'}}})
  })
  await page.addInitScript(() => localStorage.setItem('simple-harness.model.v1', JSON.stringify({server:'http://127.0.0.1:11434', model:'test'})))
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = name => page.getByRole('button', {name,exact:true})
  const input = page.getByRole('textbox', {name:'Сообщение',exact:true})
  const send = async text => {
    await input.fill(text)
    await input.press('Enter')
    await page.waitForFunction(() => !document.querySelector('textarea[aria-label="Сообщение"]').value &&
      !document.querySelector('.answer[aria-busy=true]'))
  }
  await send('Запомни, что меня зовут братишка.')
  await button('Память обновлена').waitFor()
  await send('Мой пароль: sample123')
  await send('Обсудим инструменты')
  await send('Neovim')
  await send('Тёмная тема. Основной язык — Rust.')
  await button('Новый диалог').click()
  await send('Что ты обо мне знаешь?')
  const system = turns.at(-1).find(item => item.role === 'system').content
  for (const text of ['братишка', 'Neovim', 'тёмную тему', 'Rust']) assert.ok(system.includes(text), system)
  assert.doesNotMatch(system, /Лондон|sample123|Скрытая часть/)
  assert.doesNotMatch(JSON.stringify(analyses), /sample123|Скрытая часть/)
  await page.reload()
  await button('Память').click()
  assert.equal(await page.locator('.collection-row').count(), 4)
  await button('Чат').click()
  await send('Меня зовут брат')
  await button('Память обновлена').click()
  await page.locator('.collection-row').filter({hasText:'Меня зовут брат'}).waitFor()
  assert.equal(await page.locator('.collection-row').filter({hasText:'братишка'}).count(), 0)
})

test('a manual edit wins over pending extraction, deletion refreshes the current dialogue and save failures are visible', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600}})
  page.setDefaultTimeout(4000)
  const turns = []
  let release
  const pending = new Promise(resolve => { release = resolve })
  await page.route('**/__msa-dev/models', async route => {
    const {messages} = route.request().postDataJSON()
    let content = 'Хорошо'
    if (messages[0].content.startsWith('Extract ')) {
      const {message} = JSON.parse(messages.at(-1).content)
      if (message === 'Теперь живу в Омске') {
        await pending
        content = JSON.stringify({target:'user', text:'Живу в Омске', previous:'Живу в Казани', evidence:message})
      } else content = 'not-valid-json'
    } else turns.push(messages)
    await route.fulfill({json:{data:{content}}})
  })
  await page.addInitScript(() => {
    localStorage.setItem('simple-harness.model.v1', JSON.stringify({server:'http://127.0.0.1:11434',model:'test'}))
    localStorage.setItem('simple-harness.memory.user', 'Живу в Казани')
    localStorage.setItem('simple-harness.dialogues.v1',JSON.stringify({current:'old',chats:[
      {id:'old',draft:'',messages:[],images:[],skill:'auto',memory:'Устаревшая запись'},
    ]}))
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = name => page.getByRole('button', {name,exact:true})
  const send = async text => {
    const input = page.getByRole('textbox', {name:'Сообщение',exact:true})
    await input.fill(text)
    await input.press('Enter')
    await page.waitForFunction(() => !document.querySelector('textarea[aria-label="Сообщение"]').value &&
      !document.querySelector('.answer[aria-busy=true]'))
  }
  await send('Теперь живу в Омске')
  assert.match(turns[0][0].content, /Живу в Казани/)
  assert.doesNotMatch(turns[0][0].content, /Устаревшая запись/)
  await button('Память').click()
  await page.getByRole('status').filter({hasText:'Проверяю'}).waitFor()
  await button('Живу в Казани').click()
  await page.getByLabel('Запись',{exact:true}).fill('Живу в Туле')
  await button('Сохранить').click()
  release()
  await page.getByRole('status').filter({hasText:'Проверяю'}).waitFor({state:'detached'})
  await button('Чат').click()
  await send('Где живу?')
  assert.match(turns[1][0].content,/Живу в Туле/)
  assert.doesNotMatch(turns[1][0].content,/Казани|Омске/)
  await button('Память').click()
  await button('Живу в Туле').click()
  await button('Удалить').click()
  await button('Чат').click()
  await send('Что помнишь?')
  assert.doesNotMatch(turns[2][0].content,/Туле|Казани|Омске/)
  await send('Обычно езжу поездом')
  await button('Память не обновилась').click()
  await page.getByRole('alert').filter({hasText:'разобрать ответ'}).waitFor()
  await button('Чат').click()
  await send('Остались записи?')
  assert.equal(await page.locator('.answer').last().locator('.memory-notice').count(), 0)
})
