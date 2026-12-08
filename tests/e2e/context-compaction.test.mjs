import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

test('compaction updates the meter and checkpoint, never removes original turns or replays after reload', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch({channel:'msedge',args:['--disable-gpu']})
  t.after(() => browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600}})
  const sent = []
  let release
  const gate = new Promise(resolve=>{ release=resolve })
  await page.addInitScript(() => {
    localStorage.setItem('simple-harness.model.v1', JSON.stringify({server:'http://127.0.0.1:11434',model:'test'}))
    const key='simple-harness.dialogues.v2'
    if (localStorage.getItem(key)) return
    localStorage.setItem(key,JSON.stringify({current:'a',bots:[{id:'a',name:'A',title:'A',description:'Цель',memoryEnabled:false,contextWindow:4096}],
      chats:[{id:'a',botId:'a',draft:'',images:[],skill:'auto',messages:Array.from({length:42},(_,i)=>({
        role:i%2?'assistant':'user',content:'marker-'+i+'-'+ 'x'.repeat(85)
      }))}]}))
  })
  await page.route('**/__msa-dev/models',async route=>{
    const body=route.request().postDataJSON()
    sent.push(body)
    if (body.messages[0].content.startsWith('Сожми') && sent.length===1) await gate
    return route.fulfill({json:{data:{content:body.messages[0].content.startsWith('Сожми')?'Резюме: устойчивая цель':'Рабочий ответ'}}})
  })
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await page.getByLabel('Сообщение',{exact:true}).fill('Что дальше?')
  await page.getByRole('button',{name:'Отправить',exact:true}).click()
  await page.getByText('Сжатие…',{exact:false}).first().waitFor()
  release()
  await page.getByText('Рабочий ответ',{exact:true}).waitFor()
  await page.getByText('Сжато · Контекст',{exact:false}).waitFor()
  const bottom=sent.at(-1)
  assert.equal(bottom.maxTokens,512)
  assert.match(bottom.messages[0].content,/Резюме: устойчивая цель/)
  assert.doesNotMatch(JSON.stringify(bottom.messages), /marker-0-/)
  assert.match(JSON.stringify(bottom.messages), /marker-41-/)
  const snapshot = () => page.evaluate(() => JSON.parse(localStorage.getItem('simple-harness.dialogues.v2')).chats[0])
  const first=await snapshot()
  assert.equal(first.messages.length,44)
  assert.ok(first.summary.covered>0)
  const count=sent.length
  await page.reload()
  await page.getByText('Рабочий ответ',{exact:true}).waitFor()
  assert.equal((await snapshot()).summary.covered,first.summary.covered)
  assert.equal(sent.length,count)
})