import assert from 'node:assert/strict'
import {test} from 'node:test'
import {createRequire} from 'node:module'
import {pathToFileURL} from 'node:url'
const require=createRequire(new URL('../../apps/package.json',import.meta.url))
const {chromium}=require('playwright-core')
const {preview}=await import(pathToFileURL(require.resolve('vite')).href)

test('registered bot editor restores the committed prompt over a stale renderer cache',async t=>{
  const server=await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(()=>server.close())
  const browser=await chromium.launch(process.env.HARNESS_CHROMIUM?{executablePath:process.env.HARNESS_CHROMIUM}:{channel:'msedge'})
  t.after(()=>browser.close())
  const page=await browser.newPage()
  await page.addInitScript(()=>{
    const chat={id:'chat',botId:'bot',messages:[],images:[],draft:'',skill:'auto'}
    const bot={id:'bot',registeredChatId:'chat',name:'Fixture',title:'QA',description:'Old instruction',memoryEnabled:false}
    // Deliberately restore an older WebView cache at each boot.
    localStorage.setItem('simple-harness.dialogues.v2',JSON.stringify({current:'chat',chats:[chat],bots:[bot]}))
  })
  await page.goto('http://127.0.0.1:'+server.httpServer.address().port)
  async function open(){
    await page.getByRole('button',{name:'Боты',exact:true}).click()
    await page.getByRole('button',{name:'Настройки бота: QA'}).click()
    return page.getByRole('dialog',{name:'Настройки бота'})
  }
  let editor=await open()
  await editor.getByLabel('Описание',{exact:true}).fill('New instruction')
  await editor.getByRole('button',{name:'Сохранить бота'}).click()
  await editor.waitFor({state:'hidden'})
  await page.reload()
  editor=await open()
  assert.equal(await editor.getByLabel('Описание',{exact:true}).inputValue(),'New instruction')
  const [saved]=await page.evaluate(()=>JSON.parse(localStorage.getItem('simple-harness.dialogues.v2')).bots)
  assert.deepEqual(saved.promptVersions,['Old instruction'])
})
