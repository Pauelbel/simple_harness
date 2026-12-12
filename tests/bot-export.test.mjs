import assert from 'node:assert/strict'
import {test} from 'node:test'
import {createRequire} from 'node:module'
import {pathToFileURL} from 'node:url'
const requireApp=createRequire(new URL('../apps/package.json',import.meta.url))
const {createServer}=await import(pathToFileURL(requireApp.resolve('vite')).href)
const {chromium}=requireApp('playwright-core')

test('bot export reviews saved fields and handles refusal and save-dialog cancellation',async t=>{
  const vite=await createServer({mode:'package-lab',server:{host:'127.0.0.1',port:0,strictPort:false,hmr:false}})
  t.after(()=>vite.close())
  await vite.listen()
  const browser=await chromium.launch(process.env.HARNESS_CHROMIUM?{executablePath:process.env.HARNESS_CHROMIUM}:{channel:'msedge'})
  t.after(()=>browser.close())
  const page=await browser.newPage({viewport:{width:800,height:600}})
  const origin='http://127.0.0.1:'+vite.httpServer.address().port
  await page.route(origin+'/fixture',route=>route.fulfill({contentType:'text/html',body:'<main></main>'}))
  await page.goto(origin+'/fixture')
  await page.evaluate(async()=>{
    const {default:Component}=await import('/src/screens/BotExport.svelte')
    const {mount}=await import('/node_modules/.vite/deps/svelte.js')
    window.calls=[]
    window.__TAURI_INTERNALS__={invoke:async(command,args)=>{
      window.calls.push({command,args})
      return command==='chat_preview_bot_export'?'{"memory":["fixture"]}':false
    }}
    mount(Component,{target:document.querySelector('main'),props:{draftExportAvailable:true,chat:'chat-a',bot:{
      id:'owner',name:'A',title:'Fixture',description:'Own instruction',memoryEnabled:true,
      modelId:'secret-reference',promptVersions:['private history']
    }}})
  })
  await page.getByText('Экспорт бота',{exact:true}).click()
  const preview=page.getByRole('button',{name:'Просмотреть экспорт бота'})
  await preview.click()
  await page.getByText('{"memory":["fixture"]}',{exact:true}).waitFor()
  await page.getByRole('button',{name:'Отменить экспорт'}).click()
  assert.deepEqual(await page.evaluate(()=>window.calls.map(c=>c.command)),['chat_preview_bot_export'])
  await preview.click()
  await page.getByRole('button',{name:'Подтвердить и сохранить JSON'}).click()
  await page.getByText('Сохранение отменено.').waitFor()
  const last=await page.evaluate(()=>JSON.parse(JSON.stringify(window.calls.at(-1))))
  assert.deepEqual(last,{command:'chat_save_bot_export',args:{binding:{botId:'owner',chatId:'chat-a'},settings:{name:'A',title:'Fixture',description:'Own instruction',memoryEnabled:true},reviewed:'{"memory":["fixture"]}'}})
  const consent=page.getByRole('checkbox',{name:'Включить сохранённый черновик скрипта'})
  assert.equal(await consent.isChecked(),false)
  await consent.check()
  await preview.click()
  await page.getByText('{"memory":["fixture"]}',{exact:true}).waitFor()
  assert.equal(await page.evaluate(()=>window.calls.at(-1).args.settings.includeScriptDraft),true)

})
