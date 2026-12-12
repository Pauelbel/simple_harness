import assert from 'node:assert/strict'
import {test} from 'node:test'
import {createRequire} from 'node:module'
import {pathToFileURL} from 'node:url'
const requireApp=createRequire(new URL('../apps/package.json',import.meta.url))
const {createServer}=await import(pathToFileURL(requireApp.resolve('vite')).href)
const {chromium}=requireApp('playwright-core')

test('catalog review shows the exact query and sends one bound owner decision',async t=>{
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
    const {default:View}=await import('/src/screens/BotToolEvents.svelte')
    const {mount}=await import('/node_modules/.vite/deps/svelte.js')
    window.isTauri=true
    const callbacks=new Map()
    const events=new Map()
    window.decisions=[]
    window.__TAURI_INTERNALS__={
      transformCallback(cb){const id=callbacks.size+1;callbacks.set(id,cb);return id},
      invoke:async(cmd,args)=>{
        if(cmd==='plugin:event|listen'){events.set(args.event,callbacks.get(args.handler));return 1}
        if(cmd==='chat_decide_file_approval'){window.decisions.push(args);return true}
        throw Error(cmd)
      }
    }
    mount(View,{target:document.querySelector('main'),props:{title:()=> 'Бот A',record:()=>{}}})
    window.requestReview=token=>events.get('bot-file-approval')({payload:{
      token,bot:'a',operation:'Поиск по метаданным опубликованных навыков',path:'',change:'точный запрос'
    }})
  })
  for(const approved of [false,true]){
    const token=approved?'fixture-2':'fixture-1'
    await page.evaluate(token=>{window.requestReview(token);window.requestReview(token)},token)
    const dialog=page.getByRole('dialog')
    await dialog.getByText('Бот A · Поиск по метаданным опубликованных навыков').waitFor()
    await dialog.getByText('точный запрос',{exact:true}).waitFor()
    await dialog.getByRole('button',{name:approved?'Разрешить один раз':'Отказать'}).click()
    await dialog.waitFor({state:'hidden'})
  }
  assert.deepEqual(await page.evaluate(()=>window.decisions),[
    {token:'fixture-1',approved:false},{token:'fixture-2',approved:true}
  ])
})
