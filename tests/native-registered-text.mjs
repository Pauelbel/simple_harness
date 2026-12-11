// Windows CI only. Use a separate application identifier and a throwaway WebView profile.
import assert from 'node:assert/strict'
import {spawn,execFileSync} from 'node:child_process'
import {randomUUID} from 'node:crypto'
import {mkdtemp} from 'node:fs/promises'
import {createServer} from 'node:http'
import {createRequire} from 'node:module'
import {tmpdir} from 'node:os'
import {join,resolve} from 'node:path'
import {setTimeout as pause} from 'node:timers/promises'

if(process.platform !== 'win32' || process.env.GITHUB_ACTIONS !== 'true') throw Error('Requires an isolated Windows CI runner')
const {chromium}=createRequire(new URL('../apps/package.json',import.meta.url))('playwright-core')
const fixture=await mkdtemp(join(tmpdir(),'registered-text-'))
const identifier='ai.mysimple.desktop.test-'+randomUUID()
const target='x86_64-pc-windows-msvc'
const config={identifier,app:{windows:[{label:'main',visible:false}]}}
execFileSync('cargo',['build','--release','--locked','--manifest-path','src-tauri/Cargo.toml','--target',target,'--features','tauri/custom-protocol'],{
  env:{...process.env,TAURI_CONFIG:JSON.stringify(config)},stdio:'inherit'})
const arrivals=[]
const model=createServer(async(req,res)=>{
  let raw=''
  for await(const chunk of req) raw+=chunk
  const body=JSON.parse(raw)
  const prompt=body.messages.at(-1).content
  arrivals.push({prompt,body,res})
  if(prompt==='A1'||prompt==='cancel') return
  if(prompt==='fail'){res.writeHead(503);res.end();return}
  res.setHeader('content-type','application/json')
  res.end(JSON.stringify({choices:[{message:{content:'fixture '+prompt}}]}))
})
const listen=server=>new Promise(r=>server.listen(0,'127.0.0.1',r))
await listen(model)
const server='http://127.0.0.1:'+model.address().port
const portProbe=createServer()
await listen(portProbe)
const debug=portProbe.address().port
await new Promise(r=>portProbe.close(r))
const app=spawn(resolve('src-tauri/target',target,'release/my-simple-ai.exe'),[],{windowsHide:true,env:{...process.env,
  WEBVIEW2_USER_DATA_FOLDER:join(fixture,'webview'),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-address=127.0.0.1 --remote-debugging-port='+debug}})
let browser
async function until(check){
  const deadline=Date.now()+30000
  while(!await check()){if(Date.now()>deadline) throw Error('Timed out waiting for fixture');await pause(50)}
}
try{
  await until(async()=>{if(app.exitCode!==null) throw Error('Isolated application exited: '+app.exitCode);try{browser=await chromium.connectOverCDP('http://127.0.0.1:'+debug,{timeout:750});return true}catch{return false}})
  const context=browser.contexts()[0]
  const page=context.pages()[0]??await context.waitForEvent('page',{timeout:5000})
  await page.waitForURL(u=>u.hostname==='tauri.localhost')
  const invoke=(cmd,args={})=>page.evaluate(([cmd,args])=>window.__TAURI_INTERNALS__.invoke(cmd,args),[cmd,args])
  const stateDir=join(process.env.APPDATA,identifier)
  assert.equal(await invoke('get_notes_root'),join(stateDir,'preview-notes'))
  const a={botId:randomUUID(),chatId:randomUUID()}, b={botId:randomUUID(),chatId:randomUUID()}
  const send=(binding,text,requestId=randomUUID())=>invoke('chat_registered_text',{binding,server,model:'fixture',requestId,system:'',messages:[{role:'user',content:text}]})
  await assert.rejects(send(a,'unregistered'))
  // Only seed the owner records. All submissions, claims, sibling creation and cancellation use production code.
  const db=join(stateDir,'bot-tasks.sqlite3')
  execFileSync('python',['-c',`import sqlite3,sys
db=sqlite3.connect(sys.argv[1])
with db:
 for bot,chat in [(sys.argv[3],sys.argv[4]),(sys.argv[5],sys.argv[6])]:
  db.execute("INSERT INTO registered_bots VALUES (?,?)",(bot,sys.argv[2]))
  db.execute("INSERT INTO registered_chats VALUES (?,?)",(chat,bot))`,db,fixture,a.botId,a.chatId,b.botId,b.chatId])
  const sibling=await invoke('chat_register_sibling',{existing:a})
  await assert.rejects(send({...a,chatId:b.chatId},'foreign'))
  const first=send(a,'A1')
  await until(()=>arrivals.some(x=>x.prompt==='A1'))
  const second=send(sibling,'A2')
  await until(()=>execFileSync('python',['-c',"import sys,sqlite3; print(sqlite3.connect(sys.argv[1]).execute(\"SELECT count(*) FROM tasks WHERE status='queued'\").fetchone()[0])",db],{encoding:'utf8'}).trim()==='1')
  assert.equal((await send(b,'B')).content,'fixture B')
  assert.deepEqual(arrivals.map(x=>x.prompt),['A1','B'])
  arrivals[0].res.end(JSON.stringify({choices:[{message:{content:'fixture A1'}}]}))
  await Promise.all([first,second])
  await assert.rejects(send(a,'fail'))
  const run=randomUUID()
  const cancelled=assert.rejects(send(a,'cancel',run))
  await until(()=>arrivals.some(x=>x.prompt==='cancel'))
  await invoke('chat_cancel',{runId:run})
  await cancelled
  assert.equal((await send(a,'after')).content,'fixture after')
  assert.equal((await invoke('chat_request',{server,model:'fixture',action:'reply',messages:[{role:'user',content:'ordinary'}]})).content,'fixture ordinary')
  assert.deepEqual(arrivals.map(x=>x.prompt),['A1','B','A2','fail','cancel','after','ordinary'])
  assert.ok(arrivals.every(x=>!x.body.tools))
  console.log('PASS: native IPC, FIFO, independent bot, empty tools, error, cancellation and ordinary session')
}finally{
  await browser?.close()
  app.kill()
  model.closeAllConnections()
  model.close()
}
