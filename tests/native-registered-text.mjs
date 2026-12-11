// Windows CI only. Use a separate application identifier and a throwaway WebView profile.
import assert from 'node:assert/strict'
import {spawn,execFileSync} from 'node:child_process'
import {randomUUID} from 'node:crypto'
import {mkdtemp,writeFile,mkdir} from 'node:fs/promises'
import {createServer} from 'node:http'
import {tmpdir} from 'node:os'
import {join,resolve} from 'node:path'
import {setTimeout as pause} from 'node:timers/promises'

if(process.platform !== 'win32' || process.env.GITHUB_ACTIONS !== 'true') throw Error('Requires an isolated Windows CI runner')
const fixture=await mkdtemp(join(tmpdir(),'registered-text-'))
const identifier='ai.mysimple.desktop.test-'+randomUUID()
const target='x86_64-pc-windows-msvc'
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
// A test-only bundled frontend drives IPC in the real WebView. No debugger is enabled.
const pending=new Map()
const requests=[]
let connected=false
const control=createServer(async(req,res)=>{
  res.setHeader('access-control-allow-origin','http://tauri.localhost')
  res.setHeader('cache-control','no-store')
  if(req.headers.origin!=='http://tauri.localhost'){res.writeHead(403);return res.end()}
  if(req.url==='/next' && req.method==='GET'){
    connected=true
    return res.end(JSON.stringify(requests.splice(0)))
  }
  if(req.url==='/result' && req.method==='POST'){
    let raw=''
    for await(const part of req) raw+=part
    const {id,value,error}=JSON.parse(raw)
    const done=pending.get(id)
    if(done){pending.delete(id);error?done.reject(Error(error)):done.resolve(value)}
    return res.end()
  }
  res.writeHead(404);res.end()
})
await listen(control)
const origin='http://127.0.0.1:'+control.address().port
const assets=join(fixture,'frontend')
await mkdir(assets)
await writeFile(join(assets,'index.html'),'<!DOCTYPE html><html><head><meta charset="utf-8"></head><body><script src="driver.js"></script></body></html>')
await writeFile(join(assets,'driver.js'),`
const testOrigin=${JSON.stringify(origin)}
async function dispatch({id,cmd,args}){
  let result={id}
  try{result.value=await window.__TAURI_INTERNALS__.invoke(cmd,args)}
  catch(error){result.error=String(error)}
  await fetch(testOrigin+'/result',{method:'POST',body:JSON.stringify(result)})
}
async function poll(){
  try{for(const request of await (await fetch(testOrigin+'/next')).json()) void dispatch(request)}
  finally{setTimeout(poll,50)}
}
poll()
`)
const config={identifier,build:{frontendDist:assets},app:{windows:[{label:'main',visible:true}],security:{
  csp:"default-src 'self'; script-src 'self'; connect-src ipc: http://ipc.localhost "+origin}}}
execFileSync('cargo',['build','--release','--locked','--manifest-path','src-tauri/Cargo.toml','--target',target,'--features','tauri/custom-protocol'],{
  env:{...process.env,TAURI_CONFIG:JSON.stringify(config)},stdio:'inherit'})
const app=spawn(resolve('src-tauri/target',target,'release/my-simple-ai.exe'),[],{windowsHide:true,env:{
  ...process.env,WEBVIEW2_USER_DATA_FOLDER:join(fixture,'webview')}})
async function until(check){
  const deadline=Date.now()+60000
  while(!await check()){
    if(app.exitCode!==null)throw Error('Isolated application exited: '+app.exitCode)
    if(Date.now()>deadline)throw Error('Timed out waiting for fixture')
    await pause(50)
  }
}
function invoke(cmd,args={}){
  const id=randomUUID()
  return new Promise((resolve,reject)=>{
    const timeout=setTimeout(()=>{pending.delete(id);reject(Error('IPC timed out: '+cmd))},60000)
    pending.set(id,{resolve:value=>{clearTimeout(timeout);resolve(value)},reject:error=>{clearTimeout(timeout);reject(error)}})
    requests.push({cmd,args,id})
  })
}
try{
  await until(()=>connected)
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
  control.closeAllConnections()
  control.close()
  app.kill()
  model.closeAllConnections()
  model.close()
}
