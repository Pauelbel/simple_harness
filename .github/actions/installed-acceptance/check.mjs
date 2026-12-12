// Run only on a fresh hosted runner against the saved NSIS package.
import assert from 'node:assert/strict'
import {spawn,execFileSync} from 'node:child_process'
import {randomUUID} from 'node:crypto'
import {once} from 'node:events'
import {existsSync} from 'node:fs'
import {mkdir,mkdtemp,readdir} from 'node:fs/promises'
import {createServer} from 'node:http'
import {createRequire} from 'node:module'
import {tmpdir} from 'node:os'
import {join,resolve} from 'node:path'
import {DatabaseSync} from 'node:sqlite'
import {setTimeout as pause} from 'node:timers/promises'

assert.equal(process.platform,'win32')
assert.equal(process.env.RUNNER_ENVIRONMENT,'github-hosted')
assert.equal(process.env.GITHUB_ACTIONS,'true')
const state=join(process.env.APPDATA,'ai.mysimple.desktop')
assert.ok(!existsSync(state),'Runner must have a fresh application profile')
const fixture=await mkdtemp(join(tmpdir(),'installed-acceptance-'))
const destination=join(fixture,'installed')
const installers=(await readdir('saved-package')).filter(name=>name.endsWith('-setup.exe'))
assert.equal(installers.length,1)
execFileSync(resolve('saved-package',installers[0]),['/S','/D='+destination],{timeout:120000})
const exes=(await readdir(destination)).filter(n=>n.endsWith('.exe')&&!n.toLowerCase().includes('uninstall'))
assert.equal(exes.length,1)
const {chromium}=createRequire(import.meta.url)(join(destination,'browser-report','playwright-core'))
const original='Исходная инструкция фикстуры'
const proposed='Проверенная редакция фикстуры'
const task='Ответь словом минута'
const calls=[]
const model=createServer(async(req,res)=>{
  let raw=''
  for await(const part of req)raw+=part
  const body=JSON.parse(raw)
  const text=body.messages?.at(-1)?.content
  calls.push({text,time:Date.now(),system:body.messages.filter(m=>m.role==='system').map(m=>m.content)})
  res.setHeader('Content-Type','application/json')
  res.end(JSON.stringify({choices:[{message:{role:'assistant',content:text===original?proposed:'минута'}}]}))
})
await new Promise(r=>model.listen(0,'127.0.0.1',r))
const server='http://127.0.0.1:'+model.address().port
const bot=randomUUID(),chat=randomUUID()
const database=join(state,'bot-tasks.sqlite3')
const evidence=resolve('acceptance-evidence')
await mkdir(evidence,{recursive:true})
let app,page,browser,db,endpoint
async function until(get,why,ms=30000){
  const end=Date.now()+ms
  while(Date.now()<end){const result=await get();if(result)return result;await pause(200)}
  throw Error(why)
}
async function launch(){
  // Only the isolated test WebView exposes its loopback debugging port.
  const reserve=createServer()
  await new Promise(r=>reserve.listen(0,'127.0.0.1',r))
  const port=reserve.address().port
  await new Promise(r=>reserve.close(r))
  endpoint='http://127.0.0.1:'+port
  app=spawn(join(destination,exes[0]),[],{cwd:destination,stdio:'ignore',windowsHide:true,env:{...process.env,WEBVIEW2_USER_DATA_FOLDER:join(fixture,'webview'),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--force-renderer-accessibility --remote-debugging-address=127.0.0.1 --remote-debugging-port='+port}})
  try {
    browser=await until(async()=>{
      if(app.exitCode!==null)throw Error('Installed process exited with code '+app.exitCode)
      return chromium.connectOverCDP(endpoint,{timeout:750}).catch(()=>null)
    },'Installed WebView did not accept a local connection')
  }catch(e){
    console.log('Window diagnostics',execFileSync('powershell.exe',['-NoProfile','-Command',
      'Get-Process -Id '+app.pid+' -ErrorAction SilentlyContinue | Select-Object Responding,MainWindowTitle; @(Get-Process msedgewebview2 -ErrorAction SilentlyContinue).Count'],{encoding:'utf8'}))
    throw e
  }
  page=await until(()=>browser.contexts().flatMap(c=>c.pages()).find(p=>p.url().startsWith('http://tauri.localhost')),'Installed main window unavailable')
  await page.waitForFunction(()=>!!window.__TAURI_INTERNALS__)
}
async function quit(){
  const ended=once(app,'exit')
  await page.evaluate(()=>{void window.__TAURI_INTERNALS__.invoke('close_window',{quit:true})}).catch(()=>{})
  await ended
  await until(()=>fetch(endpoint+'/json/version').then(()=>false,()=>true),'Old WebView still running')
}
const historyKey='simple-harness.dialogues.v2'
async function saved(){return page.evaluate(([key,id])=>JSON.parse(localStorage.getItem(key)).bots.find(b=>b.id===id),[historyKey,bot])}
async function editor(){
  await page.getByRole('button',{name:'Боты',exact:true}).click()
  await page.getByRole('button',{name:'Настройки бота: Test queue'}).click()
  const modal=page.getByRole('dialog',{name:'Настройки бота'})
  const advanced=modal.locator('summary').filter({hasText:'Дополнительные настройки'})
  if(!await advanced.evaluate(e=>e.parentElement.open))await advanced.click()
  return modal
}
try{
  await launch()
  await page.evaluate(bot=>window.__TAURI_INTERNALS__.invoke('chat_task_activity',{bot}),bot)
  db=new DatabaseSync(database)
  db.prepare('INSERT INTO registered_bots VALUES (?,?)').run(bot,fixture)
  db.prepare('INSERT INTO registered_chats VALUES (?,?)').run(chat,bot)
  await page.evaluate(({key,bot,chat,original,server})=>{
    localStorage.setItem('simple-harness.model.v1',JSON.stringify({server,model:'fixture'}))
    localStorage.setItem(key,JSON.stringify({current:chat,bots:[{id:bot,registeredChatId:chat,name:'Test',title:'Test queue',description:original,memoryEnabled:false}],
      chats:[{id:chat,botId:bot,messages:[],draft:'',skill:'auto',images:[]}]}))
  },{key:historyKey,bot,chat,original,server})
  await page.reload()
  const modal=await editor()
  await modal.getByText('Расписание текстовой задачи',{exact:true}).click()
  const due=Math.ceil((Date.now()+15000)/60000)*60000
  await modal.getByLabel('Ежедневно по UTC').fill(new Date(due).toISOString().slice(11,16))
  await modal.getByLabel('Задача',{exact:true}).fill(task)
  await modal.getByRole('button',{name:'Сохранить расписание'}).click()
  await modal.getByRole('button',{name:'Отключить расписание'}).waitFor()
  assert.equal(db.prepare('SELECT next FROM text_schedules WHERE bot=?').get(bot).next,due/1000)
  const tasks=()=>db.prepare('SELECT status,request_id FROM tasks WHERE bot_id=? AND chat_id=?').all(bot,chat)
  assert.equal(tasks().length,0)
  await until(()=>tasks().some(t=>t.status==='completed'),'No automatic completed task',due-Date.now()+35000)
  await pause(18000) // Cross at least one additional 15-second tick.
  assert.equal(tasks().length,1)
  assert.ok(tasks()[0].request_id.startsWith('schedule-'))
  const arrivals=calls.filter(c=>c.text===task)
  assert.equal(arrivals.length,1)
  assert.ok(arrivals[0].time>=due && arrivals[0].time<due+35000)
  await page.screenshot({path:join(evidence,'daily-schedule.png')})
  console.log('PASS automatic minute',new Date(due).toISOString(),'model delay ms',arrivals[0].time-due,'one task and one request after another tick')
  await modal.getByText('Редакции инструкции бота',{exact:true}).click()
  const description=modal.getByLabel('Описание',{exact:true})
  const propose=modal.getByRole('button',{name:'Предложить правку описания'})
  const accept=modal.getByRole('button',{name:'Принять в черновик'})
  await propose.click()
  await accept.waitFor()
  assert.equal(await description.inputValue(),original)
  assert.equal((await saved()).description,original)
  await modal.getByRole('button',{name:'Отклонить',exact:true}).click()
  assert.equal((await saved()).description,original)
  await propose.click()
  await accept.click()
  assert.equal(await description.inputValue(),proposed)
  assert.equal((await saved()).description,original)
  await modal.getByRole('button',{name:'Отмена',exact:true}).click()
  assert.equal((await saved()).description,original)
  assert.deepEqual((await saved()).promptVersions??[],[])
  await editor()
  const again=modal.getByText('Редакции инструкции бота',{exact:true})
  if(!await again.evaluate(e=>e.parentElement.open))await again.click()
  await propose.click()
  await accept.click()
  await modal.getByRole('button',{name:'Сохранить бота'}).click()
  await modal.waitFor({state:'hidden'})
  assert.deepEqual((await saved()).promptVersions,[original])
  assert.equal((await saved()).description,proposed)
  await quit()
  await launch()
  const reopened=await editor()
  assert.equal(await reopened.getByLabel('Описание',{exact:true}).inputValue(),proposed)
  await reopened.getByText('Редакции инструкции бота',{exact:true}).click()
  await reopened.getByText('Версия 1',{exact:true}).click()
  await reopened.locator('pre').getByText(original,{exact:true}).or(reopened.locator('pre').filter({hasText:original})).first().waitFor()
  assert.deepEqual((await saved()).promptVersions,[original])
  assert.equal(tasks().length,1)
  await page.screenshot({path:join(evidence,'prompt-after-restart.png')})
  await reopened.getByRole('button',{name:'Отмена',exact:true}).click()
  await page.getByRole('textbox',{name:'Сообщение',exact:true}).fill('Проверка новой инструкции')
  await page.getByRole('button',{name:'Отправить',exact:true}).click()
  await until(()=>calls.some(c=>c.text==='Проверка новой инструкции' && c.system.some(s=>s.includes(proposed)) && !c.system.some(s=>s.includes(original))),'New instruction missing from actual model request')
  console.log('PASS original retained until approval and save; new instruction and previous version visible after process restart')
}finally{
  db?.close()
  if(app && app.exitCode===null)app.kill()
  model.closeAllConnections()
  model.close()
}
