import assert from 'node:assert/strict'
import {test} from 'node:test'
import {createRequire} from 'node:module'
import {pathToFileURL} from 'node:url'
const requireApp=createRequire(new URL('../apps/package.json',import.meta.url))
const {createServer}=await import(pathToFileURL(requireApp.resolve('vite')).href)
const {chromium}=requireApp('playwright-core')

test('script draft editor loads and saves only through the bound host commands',async t=>{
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
    const {default:Component}=await import('/src/screens/BotScriptDraft.svelte')
    const {mount}=await import('/node_modules/.vite/deps/svelte.js')
    window.calls=[]
    window.__TAURI_INTERNALS__={invoke:async(command,args)=>{
      window.calls.push({command,args})
      if(command==='chat_read_script_draft')return '# fixture'
      if(command!=='chat_save_script_draft')throw Error('unexpected command')
    }}
    mount(Component,{target:document.querySelector('main'),props:{chat:'chat-a',bot:'owner'}})
  })
  await page.getByText('Локальный черновик скрипта',{exact:true}).click()
  await page.getByRole('button',{name:'Открыть черновик скрипта'}).click()
  const editor=page.getByLabel('Текст черновика')
  assert.equal(await editor.inputValue(),'# fixture')
  const metadata={version:1,script_version:'1.2.0-rc.1',input_schema:{type:'string'},output_schema:{type:'integer'},dependencies:{example:'1.2.3'},permissions:[]}
  const check=page.getByRole('button',{name:'Проверить контракт'})
  for(const [change,message] of [
    [{},'Декларация соответствует'],
    [{version:2},'версия контракта'],
    [{script_version:'01.2.0'},'SemVer'],
    [{input_schema:{type:'unknown'}},'input_schema'],
    [{output_schema:{$ref:'https://example.invalid'}},'output_schema'],
    [{dependencies:{example:'>=1'}},'точные числовые версии'],
    [{permissions:['shell']},'permissions: []'],
    [{script_version:undefined},'Отсутствует поле script_version'],
  ]){
    await editor.fill('# script-contract: '+JSON.stringify({...metadata,...change})+'\nraise RuntimeError()')
    await check.click()
    await page.getByRole('status').filter({hasText:message}).waitFor()
  }
  await editor.fill('# updated')
  await check.click()
  await page.getByText('Первая строка должна начинаться',{exact:false}).waitFor()
  await page.getByRole('button',{name:'Сохранить черновик скрипта'}).click()
  await page.getByText('Черновик сохранён.').waitFor()
  const binding={botId:'owner',chatId:'chat-a'}
  assert.deepEqual(await page.evaluate(()=>window.calls),[
    {command:'chat_read_script_draft',args:{binding}},
    {command:'chat_save_script_draft',args:{binding,body:'# updated'}}
  ])
})
