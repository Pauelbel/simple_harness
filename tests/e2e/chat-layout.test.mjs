import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

test('wide chat layout, tab switching and drafts remain usable at desktop and compact sizes', async t => {
  const server = await preview({preview:{host:'127.0.0.1', port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:1440,height:840}})
  page.setDefaultTimeout(5000)
  await page.addInitScript(() => {
    localStorage.setItem('my-simple-ai.theme', 'light')
    if (localStorage.getItem('simple-harness.dialogues.v1')) return
    localStorage.setItem('simple-harness.dialogues.v1', JSON.stringify({
      current: 'plan',
      chats: [
        { id:'plan', images:[], skill:'auto', draft:'', messages:[
          {role:'user', content:'Собери план прогона автотестов'},
          {role:'assistant', model:'Qwen · Ollama', reasoning:'Оценка порядка шагов',
            content:'Сначала подготовим стенд.\n\n1. Проверь доступность окружения.\n2. Запусти smoke-тесты.\n3. Проверь итоговый отчёт.'},
          {role:'user', content:'Добавь проверку отчёта'},
          {role:'assistant', model:'Qwen · Ollama', content:'Добавил. Проверь в отчёте статус и число тестов.'},
        ]},
        { id:'other', images:[], skill:'auto', draft:'Черновик второго чата', messages:[
          {role:'user', content:'Чек-лист регрессии'}, {role:'assistant', content:'Проверим основные сценарии.'},
        ]},
      ],
    }))
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const button = name => page.getByRole('button', {name, exact:true})
  const input = page.getByRole('textbox',{name:'Сообщение', exact:true})
  const question = page.locator('.question').first()
  await question.waitFor()
  assert.equal(await page.locator('.question').count(), 2)
  assert.equal(await page.locator('aside:visible').count(), 1)
  assert.equal(await page.locator('.answer details').evaluate(el => el.open), false)
  const measure = () => page.evaluate(() => {
    const rect = selector => document.querySelector(selector).getBoundingClientRect()
    const chat = rect('.conversation')
    const question = rect('.question')
    const composer = rect('.composer')
    const send = rect('.send')
    return { full: Math.abs(question.left-composer.left)<2 && Math.abs(question.width-composer.width)<2 &&
      question.width/chat.width>0.90, fits: send.right<=composer.right && composer.bottom<=chat.bottom,
      inputHeight: rect('.composer textarea').height }
  })
  const wide = await measure()
  assert.ok(wide.full && wide.fits && wide.inputHeight < 42, JSON.stringify(wide))
  await input.fill('Черновик первого чата')
  await button('Чек-лист регрессии').click()
  assert.equal(await input.inputValue(), 'Черновик второго чата')
  await button('Вкладка: Собери план прогона автотестов').click()
  assert.equal(await input.inputValue(), 'Черновик первого чата')
  const screenshot = process.env.HARNESS_LAYOUT_SCREENSHOT
  if (screenshot) {
    const draft = await input.inputValue()
    await input.fill('')
    await input.blur()
    await page.screenshot({path:screenshot})
    await input.fill(draft)
  }
  await button('Закрыть вкладку «Чек-лист регрессии»').click()
  assert.equal(await button('Вкладка: Чек-лист регрессии').count(), 0)
  await button('Чек-лист регрессии').waitFor()
  await button('Открыть новый диалог').click()
  assert.equal(await input.inputValue(), '')
  await button('Вкладка: Собери план прогона автотестов').click()
  await page.setViewportSize({width:900,height:600})
  const compact = await measure()
  assert.ok(compact.full && compact.fits, JSON.stringify(compact))
  await button('Настройки').click()
  await page.getByRole('heading', {name:'Настройки', exact:true}).waitFor()
  await button('Чат').click()
  assert.equal(await input.inputValue(), 'Черновик первого чата')
})
