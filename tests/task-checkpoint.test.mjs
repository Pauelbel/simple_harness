import assert from 'node:assert/strict'
import {test} from 'node:test'
import {createRequire} from 'node:module'
import {pathToFileURL} from 'node:url'
const requireApp=createRequire(new URL('../apps/package.json',import.meta.url))
const {createServer}=await import(pathToFileURL(requireApp.resolve('vite')).href)
const {chromium}=requireApp('playwright-core')

test('task details show only the recorded checkpoint on its own row',async t=>{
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
    const {default:Component}=await import('/src/screens/BotActivity.svelte')
    const {mount}=await import('/node_modules/.vite/deps/svelte.js')
    window.__TAURI_INTERNALS__={invoke:async(command,payload)=>{
      if(command==='chat_read_page_snapshot'){
        window.pageSnapshotRequest=payload
        return window.snapshotApproved?'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aCJcAAAAASUVORK5CYII=':null
      }
      if(command==='chat_open_save_requests')return [
        {bot:'owner',chat:'sibling',position:1,request:5,attempt:2,decided:!!window.decision},
        {bot:'foreign',chat:'private-marker',position:9,request:6,attempt:1}]
      const rows=[{position:1,last_limit_checkpoint:'text_limit:loop'},{position:2,last_limit_checkpoint:'private-marker'}]
      if(command==='chat_task_activity')return rows.map(row=>({...row,status:'queued',pending:0,approvals:0,denials:0}))
      if(command==='chat_task_run_details')return rows.map(({position})=>({position,saved_results:0}))
      throw Error('unexpected command')
    }}
    mount(Component,{target:document.querySelector('main'),props:{bot:'owner',chat:'chat-a',openChat:(bot,chat)=>{window.target=[bot,chat];return true}}})
  })
  await page.getByText('Задачи и разрешения',{exact:true}).click()
  assert.equal(await page.getByRole('button',{name:'Открыть чат запроса № 6'}).count(),0)
  await page.getByRole('button',{name:'Открыть чат запроса № 5'}).click()
  assert.deepEqual(await page.evaluate(()=>window.target),['owner','sibling'])
  await page.evaluate(()=>{window.decision=true;window.target=null})
  await page.getByRole('button',{name:'Открыть чат запроса № 5'}).click()
  await page.getByText('Запрос уже закрыт или изменился.').waitFor()
  assert.equal(await page.evaluate(()=>window.target),null)
  await page.getByText(/Решение сохранено, ожидает обработки/).waitFor()
  const first=page.locator('details').filter({has:page.getByText('Подробности задачи № 1',{exact:true})}).last()
  await first.locator('summary').click()
  await first.getByText('Последняя контрольная точка ограничения — обнаружен повтор.').waitFor()
  await page.getByText('Подробности задачи № 2',{exact:true}).click()
  assert.equal(await page.getByText(/Последняя контрольная точка/).count(),1)
  assert.ok(!(await page.locator('main').innerText()).includes('private-marker'))
  await page.getByText('Снимок HTTPS-страницы',{exact:true}).click()
  await page.getByLabel('HTTPS-адрес').fill('https://example.test/guide.txt')
  await page.getByLabel('Зачем открыть').fill('Прочитать справку')
  assert.equal(await page.evaluate(()=>window.pageSnapshotRequest),undefined)
  await page.getByRole('button',{name:'Запросить снимок'}).click()
  await page.getByText('Чтение отменено.').waitFor()
  assert.equal(await page.getByRole('img',{name:'Офлайн-снимок страницы'}).count(),0)
  assert.deepEqual(await page.evaluate(()=>window.pageSnapshotRequest),{
    binding:{botId:'owner',chatId:'chat-a'},address:'https://example.test/guide.txt',goal:'Прочитать справку',
  })
  await page.evaluate(()=>{window.snapshotApproved=true})
  await page.getByRole('button',{name:'Запросить снимок'}).click()
  assert.match(await page.getByRole('img',{name:'Офлайн-снимок страницы'}).getAttribute('src'),/^data:image\/png;base64,/)
})
