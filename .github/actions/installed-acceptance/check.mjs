// Run only on a fresh hosted runner against the saved NSIS package.
import assert from 'node:assert/strict'
import {spawn,execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {existsSync} from 'node:fs'
import {mkdir,mkdtemp,readdir} from 'node:fs/promises'
import {createServer} from 'node:http'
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
const primaryFolder=await mkdtemp(join(process.env.RUNNER_TEMP,'acceptance-bot-'))
const installers=(await readdir('saved-package')).filter(name=>name.endsWith('-setup.exe'))
assert.equal(installers.length,1)
execFileSync(resolve('saved-package',installers[0]),['/S','/D='+destination],{timeout:120000})
const exes=(await readdir(destination)).filter(n=>n.endsWith('.exe')&&!n.toLowerCase().includes('uninstall'))
assert.equal(exes.length,1)
const original='Исходная инструкция фикстуры'
const proposed='Проверенная редакция фикстуры'
const task='Ответь словом минута'
const calls=[]
const model=createServer(async(req,res)=>{
  let raw=''
  for await(const part of req)raw+=part
  if(req.url==='/v1/models'){res.setHeader('Content-Type','application/json');res.end(JSON.stringify({data:[{id:'fixture'}]}));return}
  const body=JSON.parse(raw)
  const text=body.messages?.at(-1)?.content
  calls.push({text,time:Date.now(),system:body.messages.filter(m=>m.role==='system').map(m=>m.content)})
  res.setHeader('Content-Type','application/json')
  res.end(JSON.stringify({choices:[{message:{role:'assistant',content:text===original?proposed:'минута'}}]}))
})
await new Promise(r=>model.listen(0,'127.0.0.1',r))
const server='http://127.0.0.1:'+model.address().port
const database=join(state,'bot-tasks.sqlite3')
const evidence=resolve('acceptance-evidence')
await mkdir(evidence,{recursive:true})
let app,db
async function until(get,why,ms=30000){
  const end=Date.now()+ms
  while(Date.now()<end){const result=await get();if(result)return result;await pause(200)}
  throw Error(why)
}
function launch(){
  app=spawn(join(destination,exes[0]),[],{cwd:destination,stdio:'ignore',windowsHide:true,env:{...process.env,WEBVIEW2_USER_DATA_FOLDER:join(fixture,'webview'),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--force-renderer-accessibility'}})
}
async function controls(phase){
  const proc=spawn('pwsh.exe',['-NoProfile','-STA','-File',resolve('.github/actions/installed-acceptance/ui.ps1'),String(app.pid),phase,server,primaryFolder],{stdio:'inherit'})
  assert.equal((await once(proc,'exit'))[0],0,'Windows UI failed: '+phase)
}
async function stop(){
  const end=once(app,'exit')
  app.kill()
  await end
}
try {
  launch()
  await controls('setup')
  db=new DatabaseSync(database)
  const schedule=db.prepare('SELECT bot,minute,next FROM text_schedules').get()
  assert.ok(schedule)
  // Retiming this UI-saved fixture avoids changing the machine clock or waiting until 09:00.
  const due=Math.ceil((Date.now()+15000)/60000)*60000
  db.prepare('UPDATE text_schedules SET minute=?,next=? WHERE bot=?').run((due/60000)%1440,due/1000,schedule.bot)
  const tasks=()=>db.prepare('SELECT status,request_id FROM tasks WHERE bot_id=?').all(schedule.bot)
  assert.equal(tasks().length,0)
  await until(()=>tasks().some(t=>t.status==='completed'),'No automatic completed task',due-Date.now()+35000)
  await pause(18_000)
  assert.equal(tasks().length,1)
  assert.ok(tasks()[0].request_id.startsWith('schedule-'))
  const arrivals=calls.filter(c=>c.text===task)
  assert.equal(arrivals.length,1)
  assert.ok(arrivals[0].time>=due && arrivals[0].time<due+35000)
  console.log('PASS real UTC minute',new Date(due).toISOString(),'delay ms',arrivals[0].time-due,'one request and task after another tick; scheduled system messages',arrivals[0].system.length)
  await controls('prompt')
  await pause(1500)
  await stop()
  launch()
  await controls('restart')
  await until(()=>calls.some(c=>c.text==='Проверка новой инструкции' && c.system.some(s=>s.includes(proposed)) && !c.system.some(s=>s.includes(original))),'New instruction missing from actual model request')
  execFileSync('powershell.exe',['-NoProfile','-File',resolve('tests/capture-queue-window.ps1'),String(app.pid),join(evidence,'after-restart.png')])
  console.log('PASS accepted draft cancelled, original retained; explicit save, version history and new instruction in actual post-restart model request')
}finally{
  db?.close()
  if(app && app.exitCode===null)app.kill()
  model.closeAllConnections()
  model.close()
}
