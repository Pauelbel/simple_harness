import assert from 'node:assert/strict'
import {test} from 'node:test'
import {createRequire} from 'node:module'
import {pathToFileURL} from 'node:url'
const requireApp=createRequire(new URL('../apps/package.json',import.meta.url))
const {createServer}=await import(pathToFileURL(requireApp.resolve('vite')).href)
const {chromium}=requireApp('playwright-core')

test('bot limits editor reads the selected binding and can disable one limit',async t=>{
  const vite=await createServer({mode:'package-lab',server:{host:'127.0.0.1',port:5189,strictPort:false,hmr:false}})
  t.after(()=>vite.close())
  await vite.listen()
  const browser=await chromium.launch(process.env.HARNESS_CHROMIUM?{executablePath:process.env.HARNESS_CHROMIUM}:{channel:'msedge'})
  t.after(()=>browser.close())
  const page=await browser.newPage()
  const url='http://127.0.0.1:'+vite.httpServer.address().port+'/fixture'
  await page.route(url,route=>route.fulfill({contentType:'text/html',body:'<main></main>'}))
  await page.goto(url)
  await page.evaluate(async()=>{
    const {default:Component}=await import('/src/screens/BotLimits.svelte')
    const {mount}=await import('/node_modules/.vite/deps/svelte.js')
    window.calls=[]
    window.__TAURI_INTERNALS__={invoke:async(cmd,args)=>{
      window.calls.push({cmd,args})
      return args.save??{steps:4,attempts:2,seconds:15}
    }}
    mount(Component,{target:document.querySelector('main'),props:{bot:'owner',chat:'chat'}})
  })
  await page.getByText('Лимиты текстовых задач',{exact:true}).click()
  await page.waitForFunction(()=>document.querySelector('input')?.value==='4')
  await page.getByLabel('Шаги',{exact:true}).fill('8')
  await page.getByLabel('Попытки запуска').fill('')
  await page.getByLabel('Общий лимит токенов').fill('120')
  await page.getByRole('button',{name:'Сохранить лимиты'}).click()
  await page.getByText('Лимиты сохранены.').waitFor()
  assert.deepEqual(await page.evaluate(()=>window.calls.at(-1)),{cmd:'chat_text_limits',args:{binding:{botId:'owner',chatId:'chat'},save:{steps:8,attempts:null,seconds:15,tokens:120}}})
})
