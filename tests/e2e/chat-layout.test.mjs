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
    localStorage.setItem('simple-harness.dialogues.v2',JSON.stringify({bots:[{id:'a',name:'QA',title:'QA',description:'QA',memoryEnabled:false}],
      current:'a',chats:[{id:'a',botId:'a',images:[],draft:'Тест',skill:'auto',messages:[]}]}))
  },{skill,model})
  await page.goto('http://127.0.0.1:'+server.httpServer.address().port)
  const picker = page.getByRole('combobox',{name:'Навык',exact:true})
  await picker.waitFor()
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
    },[model,label,'Отключить'])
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
