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
  await button('Открыть новый сеанс').click()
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

test('compact composer keeps every action visible and the skill menu shows full names', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(()=>server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(()=>browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600}, reducedMotion:'reduce'})
  const skill = 'Проверка длинного сценария с очень подробным названием'
  const model = 'qwen4:35b-a3b-q4_K_M-with-a-long-local-alias'
  await page.addInitScript(({skill,model})=>{
    localStorage.setItem('simple-harness.skills.v1',JSON.stringify({items:[{id:'long',name:skill,description:'',body:'Check.'}]}))
    localStorage.setItem('simple-harness.model.v1',JSON.stringify({server:'http://127.0.0.1:11434',model}))
    localStorage.setItem('simple-harness.dialogues.v3',JSON.stringify({projects:[{id:'p',name:'QA'}],
      current:'a',chats:[{id:'a',projectId:'p',images:[],draft:'Тест',skill:'auto',messages:[]}]}))
  },{skill,model})
  await page.goto('http://127.0.0.1:'+server.httpServer.address().port)
  const picker = page.getByRole('combobox',{name:'Навык',exact:true})
  await picker.waitFor()
  const skillIcon = page.getByRole('button', {name:'Навыки', exact:true}).locator('svg path')
  assert.equal(await page.locator('.skill-control svg path').first().getAttribute('d'), await skillIcon.getAttribute('d'))
  const meter = page.locator('.context-meter')
  assert.match(await meter.innerText(), /≈\s*\d+\s*%/)
  assert.doesNotMatch(await meter.innerText(), /\//)
  const amount = await meter.getByRole('progressbar').getAttribute('aria-valuetext')
  assert.match(amount, /≈.+ \/ .+/)
  assert.ok((await meter.getAttribute('title')).includes(amount))
  const fits = async (width, label) => {
    await page.locator('.composer-wrap').evaluate((el,w)=>el.style.width=w+'px',width)
    const layout = await page.locator('.composer-wrap').evaluate((root, expected)=>{
      const bounds=root.getBoundingClientRect()
      const form=root.querySelector('form.composer').getBoundingClientRect()
      const bar=root.querySelector('.composer-actions')
      const controls=[...bar.querySelectorAll('.model-picker, .skill-control, .temperature')]
      const labels=controls.map(el=>el.querySelector(':scope > span'))
      return {below:controls.length===3 && bar.getBoundingClientRect().top>=form.bottom,
        buttonsFit:controls.every(el=>el.getBoundingClientRect().right<=bounds.right),
        sendInside:!!root.querySelector('form.composer > .send'),
        labelsFit:labels.length===3 && labels.every((el,i)=>el?.textContent===expected[i] && el.scrollWidth<=el.clientWidth+1)}
    },[model,label,'Как у модели'])
    assert.ok(Object.values(layout).every(Boolean), JSON.stringify({width,...layout}))
  }
  for (const width of [900,350,200]) {
    await fits(width,'Авто')
    const meterLayout = await page.locator('.composer-wrap').evaluate(el=>{
      const model=el.querySelector('.model-picker').getBoundingClientRect()
      const meter=el.querySelector('.context-meter').getBoundingClientRect()
      const bar=el.querySelector('.composer-actions')
      return {inBar:bar.contains(el.querySelector('.context-meter')),
        sameRow:meter.top<model.bottom && meter.bottom>model.top,
        rightAligned:Math.abs(meter.right-el.getBoundingClientRect().right)<2,
        fits:el.scrollWidth<=el.clientWidth}
    })
    assert.deepEqual(meterLayout,{inBar:true,sameRow:width===900,rightAligned:true,fits:true},JSON.stringify({width,...meterLayout}))
  }
  assert.equal(await picker.getAttribute('title'),'Навыки: Авто')
  await picker.click()
  assert.equal(await picker.evaluate(el=>el.matches(':open')),true)
  await page.getByRole('option',{name:skill,exact:true}).click()
  assert.equal(await picker.inputValue(),'long')
  assert.equal(await picker.getAttribute('title'),'Навыки: '+skill)
  for (const width of [650,350,200]) await fits(width,skill)
  await picker.click()
  await page.getByRole('option',{name:'Авто',exact:true}).click()
  assert.equal(await picker.getAttribute('title'),'Навыки: Авто')
})

async function openHistory(t) {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600}})
  page.setDefaultTimeout(5000)
  await page.addInitScript(() => {
    const key = 'simple-harness.dialogues.v3'
    if (localStorage.getItem(key)) return
    localStorage.setItem('simple-harness.model.v1', JSON.stringify({server:'http://127.0.0.1:11434',model:'test'}))
    localStorage.setItem(key,JSON.stringify({current:'a',projects:[{id:'p',name:'Проект'}],chats:[
      {id:'a',projectId:'p',draft:'',images:[],skill:'auto',messages:Array.from({length:24},(_,i) =>
        ({role:i%2 ? 'assistant' : 'user',content:'Реплика ' + i}))},
      {id:'b',projectId:'p',draft:'Другой сеанс',images:[],skill:'auto',messages:[]},
    ]}))
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  const input = page.getByRole('textbox',{name:'Сообщение',exact:true})
  await input.waitFor()
  return {page, input, button: name => page.getByRole('button',{name,exact:true}),
    saved: () => page.evaluate(() => JSON.parse(localStorage.getItem('simple-harness.dialogues.v3')).chats)}
}

test('draft writes coalesce and flush on navigation, retry and reload', async t => {
  const {page, input, button, saved} = await openHistory(t)
  await page.clock.install({time:new Date('2026-01-01T10:00:00Z')})
  await page.clock.pauseAt(new Date('2026-01-01T10:01:00Z'))
  await page.evaluate(() => {
    window.writes = 0
    const set = Storage.prototype.setItem
    Storage.prototype.setItem = function(key, value) {
      if (key === 'simple-harness.dialogues.v3') {
        if (window.failWrite) throw new DOMException('Full', 'QuotaExceededError')
        window.writes++
      }
      return set.call(this, key, value)
    }
  })
  await input.pressSequentially('Черновик')
  assert.equal(await page.evaluate(() => window.writes), 0)
  await page.clock.fastForward(1000)
  assert.equal(await page.evaluate(() => window.writes), 1)
  assert.equal((await saved())[0].draft, 'Черновик')
  await input.fill('Смена сеанса')
  await button('Другой сеанс').click()
  assert.equal((await saved())[0].draft, 'Смена сеанса')
  await page.clock.fastForward(1000)
  assert.equal(await page.evaluate(() => window.writes), 2)

  await input.fill('Сохранить после ошибки')
  await page.evaluate(() => { window.failWrite = true })
  await button('Реплика 0').click()
  await button('Настройки').click()
  assert.equal(await input.inputValue(), 'Сохранить после ошибки')
  assert.equal((await saved())[1].draft, 'Другой сеанс')
  assert.equal(await page.evaluate(() => dispatchEvent(new Event('beforeunload',{cancelable:true}))), false)
  await page.evaluate(() => { window.failWrite = false })
  await button('Повторить сохранение').click()
  assert.equal((await saved())[1].draft, 'Сохранить после ошибки')
  await input.fill('Смена раздела')
  await button('Настройки').click()
  assert.equal((await saved())[1].draft, 'Смена раздела')
  await button('Чат').click()
  await input.fill('Перед перезагрузкой')
  await page.reload()
  assert.equal(await input.inputValue(), 'Перед перезагрузкой')
})

test('a completed reply follows the end unless the reader has scrolled up', async t => {
  const {page, input, saved} = await openHistory(t)
  const log = page.getByRole('log',{name:'Сообщения чата'})
  const distance = () => log.evaluate(el => el.scrollHeight - el.scrollTop - el.clientHeight)
  const held = []
  await page.route('**/__msa-dev/models', route => {
    const {messages} = route.request().postDataJSON()
    if (messages[0].content.startsWith('Extract ')) return route.fulfill({json:{data:{content:'{}'}}})
    held.push(route)
  })
  for (const scrollBack of [true, false]) {
    const prompt = scrollBack ? 'Первый запрос' : 'Второй запрос'
    await input.fill(prompt)
    const reply = page.waitForRequest(request => request.url().endsWith('/__msa-dev/models') &&
      request.postDataJSON().messages.at(-1).content === prompt)
    await Promise.all([reply, input.press('Enter')])
    await page.locator('.answer[aria-busy=true]').waitFor()
    assert.equal(await page.getByRole('button', {name:'Остановить ответ'}).locator('svg').count(), 1)
    const [chat] = await saved()
    assert.equal(chat.draft, prompt)
    assert.equal(chat.lastRun.status, 'running')
    assert.ok(await distance() < 2)
    if (scrollBack) await log.evaluate(el => { el.scrollTop = 100 })
    const content = 'Ответ на ' + prompt + '\n\nПодробности.'.repeat(12)
    await held.shift().fulfill({json:{data:{content}}})
    await page.getByText('Ответ на ' + prompt,{exact:true}).waitFor()
    if (scrollBack) assert.equal(await log.evaluate(el => el.scrollTop), 100)
    else assert.ok(await distance() < 2)
  }
})
