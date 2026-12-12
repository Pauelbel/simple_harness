// Windows CI only. Use a separate application identifier and a throwaway WebView profile.
import assert from 'node:assert/strict'
import {spawn,execFileSync} from 'node:child_process'
import {randomUUID} from 'node:crypto'
import {mkdtemp,writeFile,readFile,cp,readdir,stat,rename,unlink} from 'node:fs/promises'
import {createServer} from 'node:http'
import {DatabaseSync} from 'node:sqlite'
import {tmpdir} from 'node:os'
import {join,resolve,relative,isAbsolute} from 'node:path'
import {setTimeout as pause} from 'node:timers/promises'

if(process.platform !== 'win32' || process.env.GITHUB_ACTIONS !== 'true') throw Error('Requires an isolated Windows CI runner')
const fixture=await mkdtemp(join(tmpdir(),'registered-text-'))
const identifier='ai.mysimple.desktop.test-'+randomUUID()
const target='x86_64-pc-windows-msvc'
const arrivals=[]
const embeddingRequests=[]
let embeddingFailure=''
const extractionRequests=[]
const summaryRequests=[]
let invalidSummary=false
let extractionMode='accept'
const model=createServer(async(req,res)=>{
  let raw=''
  for await(const chunk of req) raw+=chunk
  const body=JSON.parse(raw)
  if(body.messages?.[0]?.content?.startsWith('Return JSON with a single keep array')){
    summaryRequests.push(body)
    const fields=JSON.parse(body.messages[1].content)
    const keep=invalidSummary?[999]:fields.map((_,i)=>i)
    res.end(JSON.stringify({choices:[{message:{role:'assistant',content:JSON.stringify({keep})}}]}))
    return
  }
  if(body.model==='fixture-extractor'){
    assert.equal(req.url,'/v1/chat/completions')
    assert.deepEqual(body.messages.map(m=>m.role),['system','user'])
    extractionRequests.push(body)
    if(extractionMode==='fail'){res.writeHead(503);res.end();return}
    const candidate=JSON.parse(body.messages[1].content)
    assert.deepEqual(Object.keys(candidate).sort(),['evidence','kind','slot'])
    if(extractionMode==='invent')candidate.evidence='Факт: город = Прага'
    const proposal=extractionMode==='extra'?{candidate,confirmed:true}:{candidate}
    res.end(JSON.stringify({choices:[{message:{role:'assistant',content:JSON.stringify(proposal)}}]}))
    return
  }
  if(req.url==='/v1/embeddings'){
    embeddingRequests.push(body)
    if(embeddingFailure==='timeout')return
    if(embeddingFailure==='error'){res.writeHead(503);res.end();return}
    assert.equal(body.model,'fixture')
    assert.deepEqual(Object.keys(body).sort(),['input','model'])
    const data=body.input.map((input,index)=>({index,embedding:
      ['Фиолетовая папка','сиреневое хранилище'].includes(input)?[1,0]:[0,1]}))
    res.setHeader('content-type','application/json')
    res.end(JSON.stringify({data:data.reverse()}))
    return
  }
  const prompt=body.messages.at(-1).content
  arrivals.push({prompt,body,res})
  if(body.model==='fixture-held-consultant')return
  if(prompt==='schedule fixture'){
    res.end(JSON.stringify({choices:[{message:{content:'fixture '+prompt}}],usage:{prompt_tokens:9,completion_tokens:3}}))
    return
  }
  if(prompt==='палитра'){
    const facts=body.messages.filter(m=>m.role==='user' && m.content.startsWith('{"local_memory":')).flatMap(m=>JSON.parse(m.content).local_memory)
    res.end(JSON.stringify({choices:[{message:{content:facts.includes('Палитра для диаграммы: индиго')?'индиго':'нет данных'}}]}))
    return
  }
  if(prompt==='повторпалитры')return
  if(prompt==='slot holder'||prompt==='A1'||prompt==='cancel'||prompt==='hold'||prompt==='decline'||(prompt==='restart' && arrivals.filter(x=>x.prompt===prompt).length===1)) return
  if(prompt==='fail' && body.messages.some(m=>m.role==='user' && m.content.startsWith('{"consultant_reference":'))){
    res.end(JSON.stringify({choices:[{message:{content:'fixture continued'}}]}))
    return
  }
  if(prompt==='fail'){res.writeHead(503);res.end();return}
  res.setHeader('content-type','application/json')
  res.end(JSON.stringify({choices:[{message:{content:'fixture '+prompt}}]}))
})
const listen=server=>new Promise(r=>server.listen(0,'127.0.0.1',r))
await listen(model)
const server='http://127.0.0.1:'+model.address().port
// Keep the real UI, with one test script in a private copy of the bundle.
// Its controller exchanges files only through the isolated preview-notes root.
const notes=join(process.env.APPDATA,identifier,'preview-notes')
// FrontendDist tries URL before Directory. On Windows, a drive-qualified
// path parses as a URL with scheme 'c' or 'd', so no UI assets are embedded.
await import('node:fs/promises').then(fs=>fs.mkdir(resolve('src-tauri/target'),{recursive:true}))
const assets=await mkdtemp(resolve('src-tauri/target/queue-test-ui-'))
const frontendDist=relative(resolve('src-tauri'),assets).replaceAll('\\','/')
assert.ok(!isAbsolute(frontendDist) && frontendDist.startsWith('target/queue-test-ui-'))
await cp(resolve('dist'),assets,{recursive:true})
const a={botId:randomUUID(),chatId:randomUUID()}, b={botId:randomUUID(),chatId:randomUUID()}
const index=join(assets,'index.html')
await writeFile(index,(await readFile(index,'utf8')).replace('<head>','<head><script src="/queue-test.js"></script>'))
await writeFile(join(assets,'queue-test.js'),`
const stage=document.createElement('output')
stage.setAttribute('aria-live','polite')
stage.textContent='CI driver loaded'
document.documentElement.appendChild(stage)
const testBot=${JSON.stringify(a)}
localStorage.setItem('simple-harness.model.v1',JSON.stringify({server:${JSON.stringify(server)},model:'fixture'}))
if(!localStorage.getItem('simple-harness.dialogues.v2')) localStorage.setItem('simple-harness.dialogues.v2',JSON.stringify({current:testBot.chatId,
 bots:[{id:testBot.botId,registeredChatId:testBot.chatId,name:'Test',title:'Test queue',description:'Test',memoryEnabled:false}],
 chats:[{id:testBot.chatId,botId:testBot.botId,messages:[],draft:'',skill:'auto',images:[]},{id:'ordinary-durability',botId:'',messages:[{role:'user',content:'ordinary original'},{role:'assistant',content:'ordinary reply'}],draft:'ordinary draft',skill:'auto',images:[]}]}))
// Capture actual persisted WebView state before Svelte starts. For designated
// synthetic turns, replay the observed stale-cache condition deterministically.
const cached=JSON.parse(localStorage.getItem('simple-harness.dialogues.v2'))
const cachedChat=cached.chats.find(c=>c.id===testBot.chatId)
const bootIds=cachedChat.messages.filter(m=>m.turnId).map(m=>m.turnId)
let injected=null
const lastUser=cachedChat.messages.at(-2)
if(lastUser?.role==='user' && /^durability stale [12]$/.test(lastUser.content) && cachedChat.messages.at(-1)?.role==='assistant'){
 injected=lastUser.turnId
 cachedChat.messages.splice(-2)
 localStorage.setItem('simple-harness.dialogues.v2',JSON.stringify(cached))
}
async function startTest(){
 const call=(cmd,args)=>window.__TAURI_INTERNALS__.invoke(cmd,args)
 stage.textContent='CI native IPC started: '+location.origin
 const root=await call('get_notes_root')
 stage.textContent='CI native IPC returned: '+root
 if(root!==${JSON.stringify(notes)}) throw Error('Unexpected test profile: '+root)
 const record=(path,value)=>call('save_note',{path,content:JSON.stringify(value)})
 await record('ready.md',{origin:location.origin,profile:root,bootIds,injected})
 async function dispatch({id,cmd,args}){
   try {
     let value
     if(cmd==='memory-screen'){
       document.querySelector('nav button[aria-label="Память"]').click()
       await Promise.resolve()
       const toggle=document.querySelector('.memory-toggle input')
       if(!toggle.checked)toggle.click()
       value=true
     }else if(cmd==='select-embedding'){
       const select=document.querySelector('select[aria-label="Локальная модель поиска"]')
       const option=[...select.options].find(o=>o.textContent.includes('fixture'))
       if(!option)throw Error('Missing local embedding profile')
       select.value=option.value
       select.dispatchEvent(new Event('change',{bubbles:true}))
       value=true
     }else if(cmd==='enable-memory-delivery'){
       const toggle=document.querySelector('input[aria-label="Передавать память в локальный чат"]')
       if(!toggle || toggle.disabled)throw Error('Missing local chat memory setting')
       toggle.click()
       value=true
     }else if(cmd==='displayed-pair'){
       const log=document.querySelector('[role=log][data-chat-id="'+testBot.chatId+'"]')
       const questions=log?[...log.querySelectorAll('.question[data-turn-id]')].filter(q=>q.dataset.turnId===args.request):[]
       const answer=questions[0]?.nextElementSibling
       const state=JSON.parse(localStorage.getItem('simple-harness.dialogues.v2'))
       const chat=state.chats.find(c=>c.id===testBot.chatId)
       const index=chat.messages.findIndex(m=>m.turnId===args.request)
       value={chat:log?.dataset.chatId??null,current:state.current,count:questions.length,
         question:questions[0]?.textContent??'',answer:answer?.matches('.answer')?answer.textContent:'',
         pair:index<0?[]:chat.messages.slice(index,index+2).map(m=>[m.role,m.content])}
     }else if(cmd==='ordinary-original'){
       value=JSON.parse(localStorage.getItem('simple-harness.dialogues.v2')).chats.find(c=>c.id==='ordinary-durability')
     }else if(cmd==='original-turns'){
       const state=JSON.parse(localStorage.getItem('simple-harness.dialogues.v2'))
       value=state.chats.find(chat=>chat.id===testBot.chatId).messages.map(m=>[m.role,m.content])
     }else if(cmd==='memory-query'){
       const input=document.querySelector('section input[type=search]')
       input.value=args.query
       input.dispatchEvent(new Event('input',{bubbles:true}))
       await Promise.resolve()
       input.form.requestSubmit()
       value=true
     }else if(cmd==='skill-screen'){
       document.querySelector('nav button[aria-label="Навыки"]').click()
       value=true
     }else if(cmd==='skill-button'){
       const button=[...document.querySelectorAll('button')].find(b=>b.textContent.trim().startsWith(args.label) && b.getClientRects().length)
       if(!button || button.disabled) throw Error('Missing skill action '+args.label)
       button.click()
       value=true
     }else if(cmd==='choose-previous'){
       const select=document.querySelector('.published select')
       if(!select || ![...select.options].some(o=>o.value===args.id)) throw Error('Missing previous version')
       select.value=args.id;select.dispatchEvent(new Event('change',{bubbles:true}))
       value=true
     }else if(cmd==='skill-status'){
       value=[...document.querySelectorAll('.published [role=status]')].map(el=>el.textContent)
     }else if(cmd==='skill-preview'){
       const view=document.querySelector('form[aria-label="Проверка черновика"]')
       if(view) view.scrollIntoView({block:'center'})
       value=view ? {body:view.querySelector('textarea').value,id:view.querySelector('small').textContent.split(' ').pop()} : null
     }else if(cmd==='return-chat'){
       document.querySelector('aside button[aria-label="Чат"]').click()
       value=true
     }else if(cmd==='dependency-settings'){
       const clickText = text => [...document.querySelectorAll('button')].find(b=>b.textContent.trim()===text).click()
       clickText('Боты')
       await new Promise(r=>setTimeout(r,100))
       document.querySelector('[aria-label="Настройки бота: Test queue"]').click()
       await new Promise(r=>setTimeout(r,100))
       const dialog=document.querySelector('dialog[open][aria-label="Настройки бота"]')
       const field=[...dialog.querySelectorAll('fieldset')].find(el=>el.querySelector('legend')?.textContent.includes('pip')).closest('details')
       field.open=true
       const automatic=[...dialog.querySelectorAll('button')].find(b=>b.textContent.trim()==='Автоматически')
       automatic.scrollIntoView({block:'center'})
       if(!automatic.getClientRects().length) throw Error('Dependency setting hidden')
       value=true
     }else if(cmd==='read-report-button' || cmd==='export-report-button'){
       const dialog=document.querySelector('dialog[open][aria-label="Настройки бота"]')
       const summary=[...dialog.querySelectorAll('summary')].find(el=>el.textContent.trim()==='Задачи и разрешения')
       summary.parentElement.open=true
       const button=[...summary.parentElement.querySelectorAll('button')].find(el=>el.textContent.includes(cmd==='read-report-button'?'Прочитать отчёт очереди':'Экспортировать отчёт JSON'))
       button.scrollIntoView({block:'center'})
       button.click()
       value=true
     }else if(cmd==='report-result'){
       const dialog=document.querySelector('dialog[open][aria-label="Настройки бота"]')
       const field=[...dialog.querySelectorAll('summary')].find(el=>el.textContent.trim()==='Задачи и разрешения').parentElement
       if(field.querySelector('[role=alert]'))throw Error(field.querySelector('[role=alert]').textContent)
       const result=[...field.querySelectorAll('[role=status]')].find(el=>el.textContent.includes('На странице отчёта задач'))
       if(result)result.scrollIntoView({block:'center'})
       value=result?.textContent??null
     }else if(cmd==='candidate-action'){
       const dialog=document.querySelector('dialog[open][aria-label="Настройки бота"]')
       const section=[...dialog.querySelectorAll('summary')].find(el=>el.textContent.trim()===args.section)?.parentElement
       if(section)section.open=true
       const button=[...(section??dialog).querySelectorAll('button')].find(el=>el.textContent.trim()===args.button)
       if(!button || button.disabled){value=false}
       else{button.scrollIntoView({block:'center'});button.click();value=true}
     }else if(cmd==='candidate-description'){
       value=JSON.parse(localStorage.getItem('simple-harness.dialogues.v2')).bots.find(b=>b.id===testBot.botId).description
     }else if(cmd==='schedule-screen'){
       const summary=[...document.querySelectorAll('dialog[open] summary')].find(el=>el.textContent.includes('Расписание текстовой задачи'))
       summary.parentElement.open=true
       summary.scrollIntoView({block:'center'})
       value=true
     }else if(cmd==='close-dependency-settings'){
       document.querySelector('dialog[open][aria-label="Настройки бота"]').close()
       value=true
     }else if(cmd==='recovery-ui'){
       const button=[...document.querySelectorAll('button')].find(b=>b.textContent.trim()===args.label)
       if(!button) throw Error('Missing recovery action '+args.label)
       if(args.click){button.click();button.click()}
       value=true
     }else if(cmd==='visible-text'){
       value=document.body.innerText.includes(args.text)
     }else if(cmd==='update-from-form'){
       const end=Date.now()+5000
       while(!document.querySelector('input[aria-label="Дополнение к задаче"]') && Date.now()<end)await new Promise(r=>setTimeout(r,50))
       const input=document.querySelector('input[aria-label="Дополнение к задаче"]')
       if(!input || !document.body.innerText.includes('Попытка 1'))throw Error('Missing host attempt')
       input.value='continue';input.dispatchEvent(new Event('input',{bubbles:true}));await Promise.resolve();input.form.requestSubmit();value=true
     }else if(cmd==='select-task-skill'){
       const button=[...document.querySelectorAll('button')].find(b=>b.textContent.trim()==='Выбрать навык' && b.getClientRects().length)
       button.click()
       const end=Date.now()+5000
       let select
       while(!(select=document.querySelector('select[aria-label="Навык для одного сообщения"]')) && Date.now()<end)await new Promise(r=>setTimeout(r,50))
       if(!select || ![...select.options].some(o=>o.value===args.id))throw Error('Missing exact published choice')
       select.value=args.id;select.dispatchEvent(new Event('change',{bubbles:true}));value=true
     }else if(cmd==='send-from-form'){
       const input=document.querySelector('textarea[aria-label="Сообщение"]')
       if(!input)throw Error('Chat composer missing')
       input.value=args.text??'visible'
       input.dispatchEvent(new Event('input',{bubbles:true}))
       await Promise.resolve()
       input.form.requestSubmit()
       const end=Date.now()+15000
       while(!document.body.innerText.includes(args.expected??'fixture visible')){
         if(Date.now()>end)throw Error('Visible reply missing: '+(document.querySelector('[role="alert"]')?.textContent??''))
         await new Promise(r=>setTimeout(r,50))
       }
       value=args.expected??'fixture visible'
     }else{value=await call(cmd,args)}
     await record('reply-'+id+'.md',{value})
   }catch(e){await record('reply-'+id+'.md',{error:String(e)})}
 }
 let seq=1
 try{seq=JSON.parse(await call('read_note',{path:'cursor.md'})).next}catch{}
 async function poll(){
   try{
     const raw=await call('read_note',{path:'cmd-'+seq+'.md'})
     seq++
     await record('cursor.md',{next:seq})
     void dispatch(JSON.parse(raw))
   }catch{}
   setTimeout(poll,50)
 }
 poll()
}
window.addEventListener('DOMContentLoaded',()=>startTest().catch(e=>stage.textContent='CI driver error: '+String(e)))
`)
const config={identifier,productName:'Queue acceptance fixture',build:{frontendDist,beforeBuildCommand:null},
 app:{windows:[{label:'main',title:'Queue acceptance fixture',visible:true}]}}
const configPath=join(fixture,'tauri.test.json')
await writeFile(configPath,JSON.stringify(config))
execFileSync(process.execPath,[resolve('node_modules/@tauri-apps/cli/tauri.js'),'build','--ci','--target',target,
  '--config',configPath,'--bundles','nsis','--','--locked'],{stdio:'inherit'})
const bundle=resolve('src-tauri/target',target,'release/bundle/nsis')
const installers=(await readdir(bundle)).filter(f=>f.startsWith('Queue acceptance fixture_') && f.endsWith('-setup.exe'))
assert.equal(installers.length,1,'Expected the isolated NSIS fixture')
const destination=join(fixture,'installed')
execFileSync(join(bundle,installers[0]),['/S','/D='+destination],{timeout:120000})
const executables=(await readdir(destination)).filter(f=>f.endsWith('.exe') && !f.toLowerCase().includes('uninstall'))
assert.equal(executables.length,1)
const exe=join(destination,executables[0])
assert.ok((await stat(join(destination,'agent-runtime','python.exe'))).isFile())
console.log('Launching installed NSIS fixture:',exe)
const helper=join(destination,'browser-report')
const cleanEnv=Object.fromEntries(['SystemRoot','WINDIR','ProgramFiles','ProgramFiles(x86)','TEMP','TMP','LOCALAPPDATA','APPDATA','PROGRAMDATA','USERPROFILE'].map(key=>[key,process.env[key]]).filter(([,v])=>v))
cleanEnv.PATH=join(cleanEnv.SystemRoot,'System32')
const probe=await import('node:child_process').then(({spawnSync})=>spawnSync(join(helper,'node.exe'),[join(helper,'report.cjs'),join(fixture,'probe-profile'),'7'],{cwd:helper,env:cleanEnv,encoding:'utf8',timeout:45000}))
assert.equal(probe.status,0,'Installed helper stage code '+probe.status)
assert.equal(probe.stdout,'7')
// Fixed offline input: any interpretation as markup changes the DOM, which the helper rejects.
const literal='Fixture <img src="https://page.invalid/private"> & <script>throw 1</script>'
for(const bot of [a,b]){
  const profile=join(fixture,'browser-page-'+bot.botId)
  const png=execFileSync(join(helper,'node.exe'),[join(helper,'report.cjs'),profile,'--snapshot'],
    {cwd:helper,env:cleanEnv,input:literal,timeout:45000,maxBuffer:4*1024*1024})
  assert.deepEqual([...png.subarray(0,8)],[137,80,78,71,13,10,26,10])
  assert.ok((await stat(profile)).isDirectory())
}
const launch=()=>spawn(exe,[],{cwd:destination,stdio:'inherit',env:{...process.env,
  WEBVIEW2_USER_DATA_FOLDER:join(fixture,'webview')}})
let app=launch()
async function until(check,stage='fixture condition'){
  const deadline=Date.now()+60000
  while(!await check()){
    if(app.exitCode!==null)throw Error('Installed application exited: '+app.exitCode)
    if(Date.now()>deadline)throw Error('Timeout: '+stage)
    await pause(50)
  }
}
let seq=0
async function invoke(cmd,args={}){
  const id=++seq
  const path=join(notes,'cmd-'+id+'.md')
  await writeFile(path+'.tmp',JSON.stringify({cmd,args,id}))
  await rename(path+'.tmp',path)
  const reply=join(notes,'reply-'+id+'.md')
  await until(()=>stat(reply).then(()=>true,()=>false),cmd)
  const {value,error}=JSON.parse(await readFile(reply,'utf8'))
  if(error)throw Error(error)
  return value
}
try{ acceptance: {
  await until(()=>stat(join(notes,'ready.md')).then(()=>true,()=>false),'bundled frontend native IPC handshake')
  const ready=JSON.parse(await readFile(join(notes,'ready.md'),'utf8'))
  assert.equal(ready.profile,notes)
  assert.equal(ready.origin,'http://tauri.localhost')
  console.log('Confirmed bundled frontend and native IPC in unique Windows profile')
  const stateDir=join(process.env.APPDATA,identifier)
  // Direct fixture callers consume their own replies, as the composer does.
  // Leave interrupted requests to the production recovery UI.
  const send=async(binding,text,requestId=randomUUID(),selectedVersion,memorySearch)=>{
    const reply=await invoke('chat_registered_text',{binding,selectedVersion,server,model:'fixture',requestId,system:'',memorySearch,messages:[{role:'user',content:text}]})
    await invoke('chat_acknowledge_result',{binding,request:requestId})
    return reply
  }
  await assert.rejects(send(a,'unregistered'))
  // Only seed the owner records. All submissions, claims, sibling creation and cancellation use production code.
  const db=join(stateDir,'bot-tasks.sqlite3')
  execFileSync('python',['-c',`import sqlite3,sys
db=sqlite3.connect(sys.argv[1])
with db:
 for bot,chat in [(sys.argv[3],sys.argv[4]),(sys.argv[5],sys.argv[6])]:
  db.execute("INSERT INTO registered_bots VALUES (?,?)",(bot,sys.argv[2]))
  db.execute("INSERT INTO registered_chats VALUES (?,?)",(chat,bot))`,db,fixture,a.botId,a.chatId,b.botId,b.chatId])
  function testCount(binding){
    const audit=new DatabaseSync(db,{readOnly:true})
    try{return audit.prepare('SELECT count(*) AS n FROM tasks WHERE bot_id=?').get(binding.botId).n}
    finally{audit.close()}
  }
  async function checkAdviceAndProposal(){
  const original='Только текстовая фикстура'
  assert.equal(await invoke('chat_prompt_proposal',{server,model:'fixture',original}),'fixture '+original)
  await assert.rejects(invoke('chat_prompt_proposal',{server:'https://example.invalid',model:'fixture',original}))
  console.log('PASS: installed local text prompt proposal')
  const failed=randomUUID()
  await assert.rejects(send(a,'fail'))
  await assert.rejects(send(a,'fail',failed))
  const advisor={source:a,consultant:b,failedRequest:failed,server,model:'fixture'}
  const recommendation=(await invoke('chat_text_consultation',advisor)).content
  assert.ok(recommendation)
  assert.notEqual((await invoke('chat_recovery_detail',{binding:b}))?.request,'consult-'+failed)
  assert.deepEqual(arrivals.at(-1).body.messages.map(m=>m.role),['user'])
  assert.equal(arrivals.at(-1).body.tools,undefined)
  assert.equal(await invoke('chat_text_consultation',advisor),null)
  const callsBeforeRestart=arrivals.length
  execFileSync('taskkill',['/PID',String(app.pid),'/T','/F'])
  await unlink(join(notes,'ready.md'))
  app=launch()
  await until(()=>stat(join(notes,'ready.md')).then(()=>true,()=>false),'consultation restart')
  const paused=await invoke('chat_recovery_detail',{binding:a})
  assert.equal(paused?.request,failed)
  assert.equal(paused.completed,false)
  assert.equal(arrivals.length,callsBeforeRestart)
  const next={binding:a,request:failed,resume:true}
  await assert.rejects(invoke('chat_registered_recover',{...next,binding:b}))
  await until(()=>invoke('visible-text',{text:'Продолжить задачу'}),'consultation recovery action')
  await invoke('recovery-ui',{label:'Продолжить задачу',click:true})
  const restored=async()=>{
    const pair=await invoke('displayed-pair',{request:failed})
    return pair.count===1 && pair.answer.includes('fixture continued') &&
      JSON.stringify(pair.pair)===JSON.stringify([['user','fail'],['assistant','fixture continued']])
  }
  await until(restored,'visible consultant continuation')
  assert.equal(arrivals.length,callsBeforeRestart+1)
  const continuation=arrivals.at(-1).body
  assert.deepEqual(continuation.messages.filter(m=>m.content.startsWith('{"consultant_reference":')).map(m=>JSON.parse(m.content)),[{consultant_reference:recommendation}])
  assert.equal(continuation.tools,undefined)
  await assert.rejects(invoke('chat_registered_recover',next))
  execFileSync('taskkill',['/PID',String(app.pid),'/T','/F'])
  await unlink(join(notes,'ready.md'))
  app=launch()
  await until(()=>stat(join(notes,'ready.md')).then(()=>true,()=>false),'reopen completed consultation')
  await until(restored,'persisted consultant continuation')
  assert.equal(arrivals.length,callsBeforeRestart+1)
  await assert.rejects(invoke('chat_text_consultation',{...advisor,consultant:a}))
  const interrupted=randomUUID()
  await assert.rejects(send(a,'fail'))
  await assert.rejects(send(a,'fail',interrupted))
  const stopped=assert.rejects(invoke('chat_text_consultation',{
    ...advisor,failedRequest:interrupted,model:'fixture-held-consultant'
  }))
  await until(()=>arrivals.some(row=>row.body.model==='fixture-held-consultant'),'in-flight consultation')
  await invoke('chat_cancel',{runId:interrupted})
  await stopped
  const journal=new DatabaseSync(db,{readOnly:true})
  try{
    const record=journal.prepare(`SELECT s.status AS source,a.status AS advice,l.advice_task AS linked
      FROM consultation_intents i JOIN tasks s ON s.task_id=i.source_task
      JOIN tasks a ON a.task_id=i.advice_task LEFT JOIN consultation_links l ON l.advice_task=a.task_id
      WHERE s.request_id=?`).get(interrupted)
    assert.deepEqual({...record},{source:'failed',advice:'cancelled',linked:null})
  }finally{journal.close()}
  console.log('PASS: consultant restart, explicit continuation, duplicate and cancellation')
  }
  const taskFields=['approvals','denials','input_tokens','last_limit_checkpoint','output_tokens','pending','position','status']
  async function checkExport(){
    const limits=save=>invoke('chat_text_limits',{binding:a,save})
    const prior=await limits(null)
    const request=randomUUID()
    try{
      await limits({...prior,tokens:1})
      await assert.rejects(send(a,'report budget fixture',request),/Верхняя граница токенов неизвестна/)
    }finally{await limits(prior)}
    await invoke('chat_registered_recover',{binding:a,request,resume:false})
    const audit=new DatabaseSync(db,{readOnly:true})
    let position
    try{position=audit.prepare('SELECT position FROM tasks WHERE bot_id=? AND request_id=?').get(a.botId,request).position}
    finally{audit.close()}
    await invoke('export-report-button')
    execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/save-report-fixture.ps1'),String(app.pid),fixture])
    await until(()=>invoke('visible-text',{text:'Отчёт записан.'}))
    const report=JSON.parse(await readFile(join(fixture,'verified-report.json'),'utf8'))
    assert.deepEqual(Object.keys(report).sort(),['daily_utc_minute','local_text_skills','memory_entries','tasks','version'])
    assert.equal(report.tasks.length,Math.min(100,testCount(a)))
    for(const task of report.tasks)assert.deepEqual(Object.keys(task).sort(),taskFields)
    assert.equal(report.tasks.find(task=>task.position===position)?.last_limit_checkpoint,'text_limit:tokens')
    assert.ok(report.tasks.some(task=>task.last_limit_checkpoint===null))
    console.log('PASS: exported redacted JSON via native Save dialog')
  }
  if(process.argv.includes('--report-only')){
    const failures=[]
    await checkAdviceAndProposal().catch(e=>failures.push(e))
    await invoke('dependency-settings')
    await checkExport().catch(e=>failures.push(e))
    await invoke('read-report-button')
    execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/confirm-skill-fixture.ps1'),String(app.pid),a.botId,'-BrowserReport'])
    await until(async()=>await invoke('report-result')==='На странице отчёта задач: '+testCount(a),'installed report button')
    execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/capture-queue-window.ps1'),String(app.pid),resolve('src-tauri/target/browser-report.png')])
    console.log('PASS: installed authorized report button')
    if(failures.length)throw failures[0]
    // Keep the subsequent application package staging directory single-purpose.
    const savedBundle=await mkdtemp(resolve('src-tauri/target/report-installer-'))
    await rename(join(bundle,installers[0]),join(savedBundle,installers[0]))
    break acceptance
  }
  const failures=[]
  try {
  assert.equal(await invoke('dependency-settings'),true)
  execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/capture-queue-window.ps1'),String(app.pid),resolve('src-tauri/target/dependency-settings.png')],{stdio:'inherit'})
  const schedule=operation=>invoke('chat_schedule',{binding:a,operation})
  const fixed=Math.floor(Date.now()/86400000)*86400-86400
  const saved=await schedule({action:'save',context:{system:'schedule instruction'},minute:0,text:'schedule fixture',model:'fixture',server})
  await assert.rejects(schedule({action:'save',context:{system:'schedule instruction'},minute:0,text:'fixture',model:'fixture',server:'https://example.invalid'}))
  const testState=new DatabaseSync(db)
  testState.prepare('UPDATE text_schedules SET next=? WHERE bot=?').run(fixed-86400,a.botId)
  assert.equal(await invoke('schedule-screen'),true)
  await until(()=>invoke('visible-text',{text:'Есть пропущенная задача.'}))
  execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/capture-queue-window.ps1'),String(app.pid),resolve('src-tauri/target/schedule.png')],{stdio:'inherit'})
  const occurrence=Math.floor(Date.now()/86400000)*86400
  assert.equal(arrivals.filter(x=>x.prompt==='schedule fixture').length,0)
  await schedule({action:'skip',occurrence,revision:saved.revision})
  await assert.rejects(schedule({action:'confirm',occurrence,revision:saved.revision}))
  testState.prepare('UPDATE text_schedules SET next=? WHERE bot=?').run(fixed,a.botId)
  await schedule({action:'confirm',occurrence,revision:saved.revision})
  await assert.rejects(schedule({action:'confirm',occurrence,revision:saved.revision}))
  assert.equal(arrivals.filter(x=>x.prompt==='schedule fixture').length,1)
  const activity=await invoke('chat_task_activity',{bot:a.botId})
  assert.equal(activity[0].status,'completed')
  assert.equal(activity[0].input_tokens,9)
  assert.equal(activity[0].output_tokens,3)
  assert.equal(activity[0].last_limit_checkpoint,null)
  assert.deepEqual(Object.keys(activity[0]).sort(),taskFields)
  await invoke('chat_acknowledge_result',{binding:a,request:'schedule-'+saved.revision+'-'+occurrence})
  await schedule({action:'disable',revision:saved.revision})
  assert.equal(await schedule({action:'read'}),null)
  testState.close()
  assert.equal(await invoke('close-dependency-settings'),true)
  const skillDraft={name:'Текстовая фикстура',description:'Проверка версии',body:'Строка один.\nСтрока два.'}
  await invoke('chat_save_skill_draft',{binding:a,draft:skillDraft})
  await assert.rejects(invoke('chat_open_skill_candidate',{binding:b}))
  await invoke('skill-screen')
  await until(()=>invoke('visible-text',{text:'Общий локальный каталог'}))
  assert.equal(await invoke('skill-preview'),null)
  const openCandidate=async()=>{
    await invoke('skill-button',{label:'Открыть черновик бота'})
    let view
    await until(async()=>Boolean(view=await invoke('skill-preview')))
    assert.equal(view.body,skillDraft.body)
    return view.id
  }
  const rejected=await openCandidate()
  await invoke('skill-button',{label:'Отклонить'})
  await until(()=>invoke('visible-text',{text:'Публикация отклонена.'}))
  await assert.rejects(invoke('chat_review_skill',{binding:a,checkpoint:rejected,publish:true}))
  assert.deepEqual(await invoke('chat_latest_skill_versions',{query:''}),[])
  const approved=await openCandidate()
  execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/capture-queue-window.ps1'),String(app.pid),resolve('src-tauri/target/skill-review.png')],{stdio:'inherit'})
  await invoke('skill-button',{label:'Опубликовать локально'})
  try {
    execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/confirm-skill-fixture.ps1'),String(app.pid),approved],{stdio:'inherit'})
  } catch(error) {
    console.error('Owner review status:',await invoke('skill-status'))
    throw error
  }
  await until(()=>invoke('visible-text',{text:'Версия опубликована.'}))
  assert.deepEqual(await invoke('chat_latest_skill_versions',{query:'фикстура'}),[{id:approved,name:skillDraft.name,description:skillDraft.description}])
  assert.deepEqual(await invoke('chat_open_skill_version',{id:approved}),skillDraft)
  const catalog = new DatabaseSync(db,{readOnly:true})
  try {
    assert.deepEqual({...catalog.prepare('SELECT id,owner,contract,name,description,body FROM local_text_skill_versions WHERE id=?').get(approved)},
      {id:approved,owner:a.botId,contract:1,...skillDraft})
  } finally { catalog.close() }
  execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/capture-queue-window.ps1'),String(app.pid),resolve('src-tauri/target/skill-published.png')],{stdio:'inherit'})
  const foreignVersion=randomUUID(),unselectedVersion=randomUUID()
  const seed=new DatabaseSync(db)
  try {
    const insert=seed.prepare('INSERT INTO local_text_skill_versions VALUES (?,?,1,?,?,?)')
    insert.run(foreignVersion,b.botId,'Foreign fixture','','FOREIGN_SKILL_FIXTURE')
    insert.run(unselectedVersion,a.botId,'Earlier fixture','','UNSELECTED_SKILL_FIXTURE')
    seed.prepare('INSERT INTO text_skill_heads VALUES (?,?,?,?)').run(b.botId,'Foreign fixture',foreignVersion,foreignVersion)
  } finally {seed.close()}
  const firstBody=skillDraft.body
  skillDraft.body='Вторая опубликованная инструкция.'
  await invoke('chat_save_skill_draft',{binding:a,draft:skillDraft})
  const secondVersion=await openCandidate()
  await invoke('skill-button',{label:'Опубликовать локально'})
  const clickConfirmation=(...args)=>execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/confirm-skill-fixture.ps1'),String(app.pid),...args],{stdio:'inherit'})
  clickConfirmation(secondVersion)
  await until(()=>invoke('visible-text',{text:'Версия опубликована.'}))
  await invoke('return-chat')
  assert.equal(await invoke('send-from-form'),'fixture visible')
  const selectedAtEnqueue=message=>{
    const conn=new DatabaseSync(db,{readOnly:true})
    try {
      const rows=conn.prepare("SELECT snapshot FROM tasks WHERE bot_id=? AND chat_id=? AND json_extract(message,'$[#-1].content')=?").all(a.botId,a.chatId,message)
      assert.equal(rows.length,1,'Expected one registered task for '+message)
      return JSON.parse(rows[0].snapshot).text_skill_versions
    }
    finally {conn.close()}
  }
  assert.deepEqual(selectedAtEnqueue('visible'),[secondVersion])
  function docsFor(prompt) {
    return arrivals.filter(x=>x.prompt===prompt).map(x=>x.body.messages.filter(m=>m.role==='user' && m.content.startsWith('{"local_text_skill":')).map(m=>JSON.parse(m.content).local_text_skill))
  }
  assert.deepEqual(docsFor('visible'),[[]])
  await invoke('chat_save_skill_draft',{binding:a,draft:{...skillDraft,body:'PRIVATE_BODY_FIXTURE'}})
  await interruptAndReopen('restart',true,secondVersion)
  assert.deepEqual(docsFor('restart'),[[skillDraft.body]])
  await invoke('skill-screen')
  const history=await invoke('chat_skill_history',{binding:a,current:secondVersion})
  assert.deepEqual(history.previous,[approved])
  const change={binding:a,current:secondVersion,target:approved,revision:history.revision}
  await assert.rejects(invoke('chat_restore_skill_version',{...change,binding:b}))
  await assert.rejects(invoke('chat_restore_skill_version',{...change,revision:'stale'}))
  async function choosePrevious(decline) {
    await until(()=>invoke('visible-text',{text:skillDraft.name}))
    await invoke('skill-button',{label:skillDraft.name})
    await until(()=>invoke('visible-text',{text:'Предыдущая версия'}))
    await invoke('choose-previous',{id:approved})
    await invoke('skill-button',{label:'Выбрать для новых задач'})
    clickConfirmation(approved,secondVersion,...(decline?['-Decline']:[]))
    await until(()=>invoke('visible-text',{text:decline?'Выбор отменён.':'Для новых задач выбрана версия '+approved}))
  }
  await choosePrevious(true)
  assert.equal((await invoke('chat_latest_skill_versions',{query:skillDraft.name}))[0].id,secondVersion)
  await choosePrevious(false)
  await assert.rejects(invoke('chat_restore_skill_version',change))
  assert.equal((await invoke('chat_latest_skill_versions',{query:skillDraft.name}))[0].id,approved)
  assert.equal((await invoke('chat_open_skill_version',{id:approved})).body,firstBody)
  assert.equal((await invoke('chat_open_skill_candidate',{binding:a})).draft.body,'PRIVATE_BODY_FIXTURE')
  assert.deepEqual(selectedAtEnqueue('visible'),[secondVersion])
  execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/capture-queue-window.ps1'),String(app.pid),resolve('src-tauri/target/skill-version-selected.png')],{stdio:'inherit'})
  await invoke('skill-button',{label:skillDraft.name})
  await until(()=>invoke('visible-text',{text:'Скопировать в черновик бота'}))
  await invoke('skill-button',{label:'Скопировать в черновик бота'})
  clickConfirmation(approved,'-CopyDraft')
  await until(()=>invoke('visible-text',{text:'Сохранено в частный черновик.'}))
  assert.equal((await invoke('chat_open_skill_candidate',{binding:a})).draft.body,firstBody)
  assert.equal((await invoke('chat_open_skill_version',{id:secondVersion})).body,skillDraft.body)
  await invoke('return-chat')
  const capture=name=>execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/capture-queue-window.ps1'),String(app.pid),resolve('src-tauri/target/'+name+'.png')],{stdio:'inherit'})
  capture('recovery-before')
  assert.equal(arrivals.filter(x=>x.prompt==='restart').length,1)
  await invoke('recovery-ui',{label:'Продолжить задачу',click:true})
  await until(()=>invoke('visible-text',{text:'fixture restart'}),'recovered reply')
  assert.equal(arrivals.filter(x=>x.prompt==='restart').length,2)
  capture('recovery-after')
  assert.deepEqual(docsFor('restart'),[[skillDraft.body],[skillDraft.body]])
  await invoke('select-task-skill',{id:approved})
  const held=invoke('send-from-form',{text:'hold',expected:'fixture continue'})
  await until(()=>arrivals.some(x=>x.prompt==='hold'))
  const status=await invoke('chat_registered_status',{binding:a})
  assert.deepEqual(status.slice(1),['running',1])
  assert.deepEqual(selectedAtEnqueue('hold'),[approved])
  assert.deepEqual(docsFor('hold'),[[firstBody]])
  await assert.rejects(invoke('chat_registered_update',{binding:b,parent:status[0],request:randomUUID(),message:'foreign'}))
  await invoke('update-from-form')
  const pending=()=>execFileSync('python',['-c',"import sys,sqlite3; print(sqlite3.connect(sys.argv[1]).execute('SELECT count(*) FROM pending_updates WHERE delivered_run IS NULL').fetchone()[0])",db],{encoding:'utf8'}).trim()
  await until(()=>pending()==='1','durable update before boundary')
  execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/capture-queue-window.ps1'),String(app.pid),resolve('src-tauri/target/queue-attempt.png')],{stdio:'inherit'})
  assert.equal(arrivals.at(-1).prompt,'hold')
  arrivals.at(-1).res.end(JSON.stringify({choices:[{message:{content:'first draft'}}]}))
  assert.equal(await held,'fixture continue')
  assert.deepEqual(arrivals.at(-1).body.messages.slice(-2).map(x=>x.content),['hold','continue'])
  const sibling=await invoke('chat_register_sibling',{existing:a})
  const memory=(binding,operation)=>invoke('chat_manual_bot_memory',{binding,operation})
  await memory(sibling,{kind:'add',text:'Фиолетовая папка'})
  assert.deepEqual(await memory(b,{kind:'search',query:'папка'}),[])
  await assert.rejects(memory({...b,chatId:sibling.chatId},{kind:'search',query:''}))
  await assert.rejects(send({...a,chatId:b.chatId},'foreign'))
  const first=send(a,'A1')
  await until(()=>arrivals.some(x=>x.prompt==='A1'))
  const second=send(sibling,'A2')
  await until(()=>execFileSync('python',['-c',"import sys,sqlite3; print(sqlite3.connect(sys.argv[1]).execute(\"SELECT count(*) FROM tasks WHERE status='queued'\").fetchone()[0])",db],{encoding:'utf8'}).trim()==='1')
  assert.equal((await send(b,'B')).content,'fixture B')
  assert.deepEqual(arrivals.map(x=>x.prompt),['schedule fixture','visible','restart','restart','hold','continue','A1','B'])
  arrivals.find(x=>x.prompt==='A1').res.end(JSON.stringify({choices:[{message:{content:'fixture A1'}}]}))
  await Promise.all([first,second])
  await assert.rejects(send(a,'fail'))
  const run=randomUUID()
  const cancelled=assert.rejects(send(a,'cancel',run))
  await until(()=>arrivals.some(x=>x.prompt==='cancel'))
  await invoke('chat_cancel',{runId:run})
  await cancelled
  await assert.rejects(send(a,'cancel',run))
  assert.equal((await send(a,'after')).content,'fixture after')
  assert.equal((await invoke('chat_request',{server,model:'fixture',action:'reply',messages:[{role:'user',content:'ordinary'}]})).content,'fixture ordinary')
  assert.deepEqual(arrivals.map(x=>x.prompt),['schedule fixture','visible','restart','restart','hold','continue','A1','B','A2','fail','cancel','after','ordinary'])
  assert.deepEqual(docsFor('continue'),[[firstBody]])
  for(const prompt of ['A1','A2','B','after','ordinary']) assert.deepEqual(docsFor(prompt),[[]])
  assert.ok(arrivals.every(x=>!x.body.tools?.length))
  const beforeRejected=arrivals.length
  await assert.rejects(send(a,'foreign published choice',randomUUID(),foreignVersion))
  await assert.rejects(send(b,'foreign skill',randomUUID(),approved))
  await assert.rejects(send({...a,chatId:b.chatId},'mixed binding',randomUUID(),approved))
  await assert.rejects(send(a,'outdated choice',randomUUID(),secondVersion))
  // Simulate a future contract in the disposable profile; even a matching head is ineligible.
  const future=randomUUID(),oversized=randomUUID()
  const fixtures=new DatabaseSync(db)
  try {
    fixtures.exec('PRAGMA ignore_check_constraints=ON')
    fixtures.prepare('INSERT INTO local_text_skill_versions VALUES (?,?,2,?,?,?)').run(future,a.botId,'Future','','FUTURE_CONTENT_FIXTURE')
    fixtures.prepare('INSERT INTO text_skill_heads VALUES (?,?,?,?)').run(a.botId,'Future',future,future)
    fixtures.prepare('INSERT INTO local_text_skill_versions VALUES (?,?,1,?,?,?)').run(oversized,a.botId,'Large','','ы'.repeat(2049))
    fixtures.prepare('INSERT INTO text_skill_heads VALUES (?,?,?,?)').run(a.botId,'Large',oversized,oversized)
  } finally {fixtures.close()}
  await assert.rejects(send(a,'incompatible choice',randomUUID(),future))
  await assert.rejects(send(a,'oversized choice',randomUUID(),oversized))
  assert.equal(arrivals.length,beforeRejected)
  console.log('PASS: loopback old body before and after recovery, selected body after rollback, no unselected or incompatible context')
  async function postWithoutReply(cmd,args){
    const id=++seq
    const file=join(notes,'cmd-'+id+'.md')
    await writeFile(file+'.tmp',JSON.stringify({id,cmd,args}))
    await rename(file+'.tmp',file)
  }
  async function interruptAndReopen(prompt,force,selectedVersion){
    await postWithoutReply('chat_registered_text',{
      binding:a,selectedVersion,server,model:'fixture',requestId:randomUUID(),system:'',messages:[{role:'user',content:prompt}]
    })
    await until(()=>arrivals.some(x=>x.prompt===prompt))
    if(force){
      execFileSync('taskkill',['/PID',String(app.pid),'/T','/F'])
    }else{
      const exited=new Promise(resolve=>app.once('exit',resolve))
      await postWithoutReply('close_window',{quit:false})
      const timeout=AbortSignal.timeout(15000)
      await Promise.race([exited,new Promise((_,reject)=>timeout.addEventListener('abort',()=>reject(Error('Close did not pause and exit'))))])
    }
    await unlink(join(notes,'ready.md'))
    app=launch()
    await until(()=>stat(join(notes,'ready.md')).then(()=>true,()=>false),'reopened installed window')
    await until(()=>invoke('visible-text',{text:'Задача приостановлена. Можно продолжить её с контрольной точки.'}),'recovery prompt')
  }
  await interruptAndReopen('decline',false)
  await invoke('recovery-ui',{label:'Отказаться',click:true})
  await until(async()=>!(await invoke('chat_registered_status',{binding:a})),'declined task')
  assert.equal(arrivals.filter(x=>x.prompt==='decline').length,1)
  const audit=new DatabaseSync(db,{readOnly:true})
  const effects=()=>audit.prepare("SELECT result FROM host_effects WHERE step='save_task_result' ORDER BY rowid").all().map(row=>row.result)
  const click=label=>invoke('recovery-ui',{label,click:true})
  const visible=text=>until(()=>invoke('visible-text',{text}),text)
  async function requestSave(text){
    await invoke('send-from-form',{text,expected:'fixture '+text})
    await visible('Сохранить результат задачи')
    await click('Сохранить результат задачи')
    await visible('Разрешить сохранение')
    const [parent,status]=await invoke('chat_registered_status',{binding:a})
    assert.equal(status,'waiting_permission')
    const savedRequest=audit.prepare("SELECT request_id FROM tasks WHERE bot_id=? AND chat_id=? AND json_extract(message,'$[#-1].content')=?").all(a.botId,a.chatId,text)
    assert.deepEqual(savedRequest.map(r=>r.request_id),[parent])
    const call=await invoke('chat_save_call',{binding:a,parent})
    return {binding:a,parent,request:call.request,attempt:call.attempt}
  }
  const pendingSave=await requestSave('first sample')
  capture('permission-before')
  const running=send(sibling,'slot holder')
  await until(()=>arrivals.at(-1)?.prompt==='slot holder','sibling owns the slot')
  await assert.rejects(invoke('chat_resolve_save',{...pendingSave,binding:sibling,approve:true}))
  await assert.rejects(invoke('chat_resolve_save',{...pendingSave,attempt:pendingSave.attempt+1,approve:true}))
  await click('Разрешить сохранение')
  await until(async()=>(await invoke('chat_registered_status',{binding:a}))?.[1]==='approved','approved and queued')
  assert.equal((await invoke('chat_registered_status',{binding:sibling}))[1],'running')
  assert.deepEqual(effects(),[])
  await assert.rejects(invoke('chat_resolve_save',{...pendingSave,approve:true}))
  arrivals.at(-1).res.end(JSON.stringify({choices:[{message:{content:'fixture slot holder'}}]}))
  await running
  await visible('Результат сохранён в хранилище задачи.')
  assert.deepEqual(effects(),['fixture first sample'])
  assert.deepEqual(audit.prepare("SELECT t.request_id,t.bot_id,t.chat_id FROM host_effects e JOIN tasks t USING(task_id) WHERE e.step='save_task_result'").all().map(r=>[r.request_id,r.bot_id,r.chat_id]),[[pendingSave.parent,a.botId,a.chatId]])
  const deniedSave=await requestSave('second sample')
  execFileSync('taskkill',['/PID',String(app.pid),'/T','/F'])
  await unlink(join(notes,'ready.md'))
  app=launch()
  await until(()=>stat(join(notes,'ready.md')).then(()=>true,()=>false),'reopened permission window')
  await visible('Отклонить сохранение')
  assert.equal((await invoke('chat_save_call',{binding:a,parent:deniedSave.parent})).request,deniedSave.request)
  assert.deepEqual(effects(),['fixture first sample'])
  await assert.rejects(invoke('chat_resolve_save',{...pendingSave,approve:false}))
  await click('Отклонить сохранение')
  await visible('Пользователь отклонил сохранение результата.')
  assert.deepEqual(effects(),['fixture first sample'])
  await assert.rejects(invoke('chat_resolve_save',{...deniedSave,approve:true}))
  assert.equal(arrivals.filter(x=>x.prompt==='second sample').length,1)
  assert.ok(arrivals.every(x=>!JSON.stringify(x.body).includes('PRIVATE_BODY_FIXTURE') && !JSON.stringify(x.body).includes('FUTURE_CONTENT_FIXTURE') && !x.body.tools?.length))
  for(const {prompt,body} of arrivals) {
    assert.ok(!JSON.stringify(body).includes('FOREIGN_SKILL_FIXTURE') && !JSON.stringify(body).includes('UNSELECTED_SKILL_FIXTURE'))
    const expected=prompt==='restart' ? skillDraft.body : ['hold','continue'].includes(prompt) ? firstBody : undefined
    const withSkill=body.messages.filter(m=>m.content.includes(skillDraft.body) || m.content.includes(firstBody.split('\n')[0]))
    assert.deepEqual(withSkill,expected?[{role:'user',content:JSON.stringify({local_text_skill:expected})}]:[])
  }
  console.log('PASS: saved exact task',pendingSave.parent,'and audited every loopback request:',arrivals.length)
  audit.close()
  const [fact]=await memory(a,{kind:'search',query:'папка'})
  assert.equal(fact.chat,sibling.chatId)
  await invoke('memory-screen')
  await invoke('memory-query',{query:'папка'})
  await visible('Фиолетовая папка')
  capture('manual-memory')
  const lookup=(binding,query,provider={server,model:'fixture'})=>invoke('chat_search_bot_memory',{binding,query,provider})
  const marker='sk-QASECRETFIXTURE9999'
  const synonym='сиреневое хранилище'
  await assert.rejects(memory(a,{kind:'add',text:marker}))
  const before=embeddingRequests.length
  await assert.rejects(lookup({...b,chatId:a.chatId},synonym))
  assert.equal((await lookup(a,marker)).semantic,false)
  assert.equal((await lookup(a,synonym,{server:'https://example.invalid',model:'fixture'})).semantic,false)
  assert.equal(embeddingRequests.length,before)
  assert.deepEqual((await lookup(b,synonym)).entries,[])
  assert.ok(!embeddingRequests.some(r=>r.input.includes('Фиолетовая папка')))
  assert.deepEqual((await lookup(sibling,synonym)).entries.map(r=>r.id),[fact.id])
  await invoke('select-embedding')
  await invoke('memory-query',{query:synonym})
  await until(()=>embeddingRequests.some(r=>r.input.includes('Фиолетовая папка')),'selected model indexed own fact')
  assert.equal(embeddingRequests.filter(r=>r.input.includes('Фиолетовая папка')).length,1)
  for(const mode of ['error','timeout']){
    embeddingFailure=mode
    const fallback=await lookup(a,'папка')
    assert.equal(fallback.semantic,false)
    assert.deepEqual(fallback.entries.map(r=>r.id),[fact.id])
  }
  embeddingFailure=''
  await invoke('return-chat')
  await invoke('send-from-form',{text:synonym,expected:'fixture '+synonym})
  await visible('поиск по тексту и смыслу · найдено: 1')
  assert.ok(!JSON.stringify(arrivals.at(-1).body).includes('Фиолетовая папка'))
  await memory(a,{kind:'edit',id:fact.id,text:'Зелёный каталог'})
  assert.deepEqual((await lookup(a,synonym)).entries,[])
  assert.deepEqual(await memory(sibling,{kind:'search',query:'папка'}),[])
  assert.equal((await memory(sibling,{kind:'search',query:'каталог'}))[0].id,fact.id)
  await memory(sibling,{kind:'delete',id:fact.id})
  assert.deepEqual((await lookup(a,'зелень')).entries,[])
  assert.ok(!JSON.stringify(embeddingRequests).includes(marker))
  assert.deepEqual(await memory(a,{kind:'search',query:'каталог'}),[])
  console.log('PASS: isolated manual memory, sibling chat, restart, full-text search, edit and delete')
  const route={server,model:'fixture-extractor'}
  const configure=(binding,setting)=>invoke('chat_memory_extraction_settings',{binding,setting})
  assert.equal(await configure(a,{action:'read'}),null)
  const checkpointId=randomUUID()
  await send(a,'Решение: формат отчёта = Markdown',checkpointId)
  assert.equal(extractionRequests.length,0)
  await assert.rejects(configure({...a,chatId:b.chatId},{action:'enable',route}))
  await assert.rejects(configure(a,{action:'enable',route:{...route,server:'https://example.invalid'}}))
  await configure(a,{action:'enable',route})
  await invoke('chat_request_save',{binding:a,parent:checkpointId})
  const saveCheckpoint=await invoke('chat_save_call',{binding:a,parent:checkpointId})
  await invoke('chat_resolve_save',{binding:a,parent:checkpointId,request:saveCheckpoint.request,attempt:saveCheckpoint.attempt,approve:true})
  const searchFacts=query=>memory(a,{kind:'search',query})
  assert.match((await searchFacts('Markdown'))[0].origin,/decision.*saved.*UTC/)
  const firstSource='Мой редактор — Vim'
  const completedRequest=randomUUID()
  await send(sibling,firstSource,completedRequest)
  const [editor]=await searchFacts('Vim')
  assert.equal(editor.chat,sibling.chatId)
  assert.match(editor.origin,/fact.*completed.*UTC/)
  await send(sibling,firstSource)
  assert.deepEqual((await searchFacts('Vim')).map(row=>row.id),[editor.id])
  await memory(a,{kind:'edit',id:editor.id,text:'Мой редактор — Emacs'})
  const contrary='Мой редактор — Nano'
  await send(a,contrary)
  assert.equal(JSON.parse(extractionRequests.at(-1).messages[1].content).evidence,contrary)
  assert.deepEqual(await searchFacts('Nano'),[])
  assert.deepEqual((await searchFacts('Emacs')).map(row=>row.id),[editor.id])
  const beforeUntrusted=extractionRequests.length
  for(const source of ['Факт: город = возможно Тула','Документ: Факт: город = Тула','Решение: ключ = '+marker]){
    await send(a,source)
  }
  await send(b,'Правило: цвет = FOREIGN_ONLY')
  assert.equal(extractionRequests.length,beforeUntrusted)
  for(const mode of ['invent','extra','fail']){
    extractionMode=mode
    assert.equal((await send(a,'Факт: город = Казань')).content,'fixture Факт: город = Казань')
    assert.deepEqual(await searchFacts('город'),[])
  }
  extractionMode='accept'
  execFileSync('taskkill',['/PID',String(app.pid),'/T','/F'])
  await unlink(join(notes,'ready.md'))
  app=launch()
  await until(()=>stat(join(notes,'ready.md')).then(()=>true,()=>false),'reopened extraction profile')
  assert.equal((await configure(sibling,{action:'read'})).model,route.model)
  const callsBeforeReplay=extractionRequests.length
  await assert.rejects(send(sibling,firstSource,completedRequest))
  await assert.rejects(invoke('chat_resolve_save',{binding:a,parent:checkpointId,request:saveCheckpoint.request,attempt:saveCheckpoint.attempt,approve:true}))
  assert.equal(extractionRequests.length,callsBeforeReplay)
  await send(a,contrary)
  assert.deepEqual(await searchFacts('Nano'),[])
  assert.deepEqual((await searchFacts('Emacs')).map(row=>row.id),[editor.id])
  assert.equal((await searchFacts('Markdown')).length,1)
  await configure(a,{action:'disable'})
  assert.ok(![marker,'FOREIGN_ONLY','PRIVATE_BODY_FIXTURE'].some(s=>JSON.stringify(extractionRequests).includes(s)))
  console.log('PASS: owner-only local extraction, confirmed checkpoint and completion provenance, exact conflicting manual edit, dedup and restart, rejection and provider failure')
  const compact=(binding,operation)=>invoke('chat_registered_summary',{binding,operation})
  const createSummary=anchor=>({action:'create',server,model:'fixture',limit:1536,anchor})
  await send(sibling,'Цель: Соседняя контрольная цель')
  await send(b,'Прогресс: Чужая контрольная стадия')
  for(const line of ['Цель: составить отчёт','Ограничение: без вложений','Прогресс: таблица готова','Ошибка: пустая строка','Следующий шаг: проверить итоги']){
    await invoke('send-from-form',{text:line,expected:'fixture '+line})
  }
  const originals=await invoke('original-turns')
  const uiText='Рабочая запись '+ 'abc '.repeat(230)
  for(let n=0;n<3;n++)await invoke('send-from-form',{text:uiText+n,expected:'fixture '+uiText+n})
  assert.ok(arrivals.some(r=>r.body.messages.some(m=>m.content.startsWith('{"chat_summary":'))))
  const originalsAfter=await invoke('original-turns')
  const ordinaryOriginal=await invoke('ordinary-original')
  async function restartConfirmed(prompt,stale=false){
    const disk=new DatabaseSync(db,{readOnly:true})
    const record=()=>disk.prepare("SELECT request_id AS request,t.task_id AS task,t.status,p.acknowledged AS ack,json_extract(t.message,'$[#-1].content') AS prompt,json_extract(p.result,'$.content') AS answer FROM tasks t JOIN text_progress p USING(task_id) JOIN displayed_turns USING(task_id) WHERE bot_id=? AND chat_id=? AND json_extract(t.message,'$[#-1].content')=? ORDER BY position DESC LIMIT 1").get(a.botId,a.chatId,prompt)
    await until(()=>record()?.ack===1,'host committed displayed turn')
    const saved={...record()}
    assert.equal(saved.status,'completed')
    assert.equal(saved.answer,'fixture '+prompt)
    const pair=[[ 'user',prompt ],['assistant',saved.answer]]
    const visiblePair=async()=>{
      const p=await invoke('displayed-pair',{request:saved.request})
      return p.chat===a.chatId && p.current===a.chatId && p.count===1 && p.question.includes(prompt) && p.answer.includes(saved.answer) && JSON.stringify(p.pair)===JSON.stringify(pair)
    }
    await until(visiblePair,'exact committed pair visible before forced exit')
    const effects=()=>disk.prepare('SELECT count(*) AS n FROM host_effects').get().n
    const effectCount=effects(),calls=arrivals.length
    disk.close()
    execFileSync('taskkill',['/PID',String(app.pid),'/T','/F'])
    const stopped=new DatabaseSync(db,{readOnly:true})
    assert.equal(stopped.prepare("SELECT json_extract(result,'$.content') AS value FROM text_progress WHERE task_id=? AND acknowledged=1").get(saved.task).value,saved.answer)
    stopped.close()
    await unlink(join(notes,'ready.md'))
    app=launch()
    await until(()=>stat(join(notes,'ready.md')).then(()=>true,()=>false),'reopened forced-exit profile')
    const boot=JSON.parse(await readFile(join(notes,'ready.md'),'utf8'))
    if(stale)assert.ok(boot.injected===saved.request || !boot.bootIds.includes(saved.request))
    await until(visiblePair,'exact committed pair visible after forced exit')
    const after=new DatabaseSync(db,{readOnly:true})
    assert.equal(after.prepare('SELECT count(*) AS n FROM host_effects').get().n,effectCount)
    after.close()
    assert.equal(arrivals.length,calls)
    assert.deepEqual(await invoke('ordinary-original'),ordinaryOriginal)
    console.log('PASS: crash reconciliation',JSON.stringify({bot:a.botId,chat:a.chatId,request:saved.request,task:saved.task,ack:1,rawCacheHadTurn:boot.bootIds.includes(saved.request),staleInjected:boot.injected===saved.request,visibleCopies:1,additionalModelCalls:0,additionalEffects:0}))
  }
  assert.deepEqual(originalsAfter.slice(0,originals.length),originals)
  const anchor=randomUUID()
  await send(a,'Прогресс: проверка завершена',anchor)
  const summary=await compact(a,createSummary(anchor))
  for(const text of ['Цель: составить отчёт','Ограничение: без вложений','Решение: формат отчёта = Markdown','Прогресс: проверка завершена','Ошибка: пустая строка','Следующий шаг: проверить итоги'])assert.ok(summary.text.includes(text))
  const host=JSON.parse(summary.text.split('\n').at(-1).replace(/^Host @ \d+: /,''))
  assert.ok(host.denied>0 && host.approved>0 && host.saved>0 && host.updates>0)
  assert.ok(host.save_decisions.some(d=>d.request===deniedSave.request && d.decision==='denied'))
  for(const binding of [sibling,b]){
    await assert.rejects(compact(binding,createSummary(anchor)))
    await assert.rejects(invoke('chat_registered_text',{binding,server,model:'fixture',system:'',requestId:randomUUID(),summaryId:summary.id,messages:[{role:'user',content:'wrong summary'}]}))
  }
  const next=randomUUID()
  await send(a,'Ошибка: контрольная ошибка',next)
  invalidSummary=true
  await assert.rejects(compact(a,createSummary(next)))
  invalidSummary=false
  assert.equal((await compact(a,{action:'latest'})).id,summary.id)
  assert.ok(!['Соседняя контрольная цель','Чужая контрольная стадия',marker,'PRIVATE_BODY_FIXTURE',uiText].some(value=>JSON.stringify(summaryRequests).includes(value)))
  await restartConfirmed(uiText+2)
  assert.deepEqual(await invoke('original-turns'),originalsAfter)
  assert.deepEqual(await compact(a,{action:'latest'}),summary)
  assert.equal((await compact(a,createSummary(anchor))).id,summary.id)
  const newer=await compact(a,createSummary(next))
  assert.ok(newer.id>summary.id)
  const verify=new DatabaseSync(db,{readOnly:true})
  assert.equal(verify.prepare("SELECT count(*) AS n FROM host_effects WHERE step='save_task_result'").get().n,host.saved)
  verify.close()
  console.log('PASS: registered composer compaction, immutable revisions, originals after restart, scoped permissions/progress, no repeated effects, malformed reply retained previous revision')
  const newChat=await invoke('chat_register_sibling',{existing:a})
  const searchOptions={memoryLimit:768,inputLimit:5400}
  const ask=(binding,text='палитра',id=randomUUID(),options=searchOptions)=>send(binding,text,id,undefined,options)
  const consent=(binding,setting)=>invoke('chat_memory_delivery',{binding,setting})
  const enable={action:'enable',route:{server,model:'fixture'}}
  const memoryRows=body=>body.messages.filter(m=>m.role==='user' && m.content.startsWith('{"local_memory":'))
  const oldFact='Палитра для диаграммы: киноварь'
  const corrected='Палитра для диаграммы: индиго'
  const removed='Палитра для диаграммы: малахит'
  const privateMarker='sk-DELIVERYTEST9999'
  assert.equal(await consent(newChat,{action:'read'}),null)
  await memory(a,{kind:'add',text:oldFact})
  const [color]=await searchFacts('киноварь')
  await memory(sibling,{kind:'edit',id:color.id,text:corrected})
  await memory(a,{kind:'add',text:removed})
  const [obsolete]=await searchFacts('малахит')
  await memory(a,{kind:'delete',id:obsolete.id})
  await assert.rejects(memory(a,{kind:'add',text:'Палитра '+privateMarker}))
  assert.equal((await ask(newChat)).content,'нет данных')
  await assert.rejects(consent({...a,chatId:b.chatId},enable))
  await invoke('memory-screen')
  await until(async()=>!(await consent(a,{action:'read'})),'default consent off')
  await invoke('enable-memory-delivery')
  await until(async()=>(await consent(newChat,{action:'read'}))?.model==='fixture','explicit consent from memory UI')
  await visible('Разрешённая модель: fixture')
  capture('memory-delivery')
  const sentId=randomUUID()
  assert.equal((await ask(newChat,'палитра',sentId)).content,'индиго')
  const actual=arrivals.at(-1).body
  assert.deepEqual(memoryRows(actual).map(m=>JSON.parse(m.content)),[{local_memory:[corrected]}])
  assert.ok(actual.messages.every(m=>m.role!=='system'||!m.content.includes(corrected)) && !actual.tools?.length)
  await memory(b,{kind:'add',text:'Палитра чужого бота: охра'})
  const scheduledOwner=await schedule({action:'save',minute:0,text:'палитра',model:'fixture',server,
    context:{system:'schedule owner instruction',selectedVersion:approved,memorySearch:searchOptions}})
  const clockDb=new DatabaseSync(db)
  try {
    const day=Math.floor(Date.now()/86400000)*86400
    clockDb.prepare('UPDATE text_schedules SET next=? WHERE bot=?').run(day,a.botId)
    const confirm={action:'confirm',occurrence:day,revision:scheduledOwner.revision}
    const before=arrivals.length
    await schedule(confirm)
    await assert.rejects(schedule(confirm))
    assert.equal(arrivals.length,before+1)
    const outbound=arrivals.at(-1).body
    assert.ok(outbound.messages[0].content.includes('schedule owner instruction'))
    assert.deepEqual(memoryRows(outbound).map(m=>JSON.parse(m.content)),[{local_memory:[corrected]}])
    assert.deepEqual(docsFor('палитра').at(-1),[firstBody])
    assert.ok(!JSON.stringify(outbound).includes('FOREIGN_SKILL_FIXTURE') && !outbound.tools?.length)
    await schedule({action:'disable',revision:scheduledOwner.revision})
  } finally {clockDb.close()}
  const stored=new DatabaseSync(db,{readOnly:true})
  assert.ok(!stored.prepare('SELECT message FROM tasks WHERE request_id=?').get(sentId).message.includes(corrected))
  stored.close()
  await assert.rejects(ask(newChat,'палитра',sentId))
  const slot=send(a,'slot holder')
  await until(()=>arrivals.at(-1)?.prompt==='slot holder','occupied delivery test slot')
  const releaseSlot=arrivals.at(-1).res
  const queuedId=randomUUID()
  const queued=ask(newChat,'палитра',queuedId)
  const pendingDelivery=new DatabaseSync(db,{readOnly:true})
  await until(()=>pendingDelivery.prepare('SELECT status FROM tasks WHERE request_id=?').get(queuedId)?.status==='queued','queued delivery')
  pendingDelivery.close()
  await consent(a,{action:'disable'})
  await consent(a,enable)
  releaseSlot.end(JSON.stringify({choices:[{message:{content:'готово'}}]}))
  await slot
  assert.equal((await queued).content,'нет данных')
  await consent(b,enable)
  assert.equal((await ask(b)).content,'нет данных')
  assert.equal((await ask(newChat,'палитра',randomUUID(),{...searchOptions,memoryLimit:8})).content,'нет данных')
  await memory(a,{kind:'add',text:'повторпалитры контроль'})
  const repeatedId=randomUUID()
  const firstAttempt=ask(newChat,'повторпалитры',repeatedId)
  await until(()=>arrivals.at(-1)?.prompt==='повторпалитры','first memory attempt')
  assert.equal(memoryRows(arrivals.at(-1).body).length,1)
  const heldResponse=arrivals.at(-1).res
  await invoke('chat_registered_update',{binding:newChat,parent:repeatedId,request:randomUUID(),message:'продолжить палитру'})
  heldResponse.end(JSON.stringify({choices:[{message:{content:'черновик'}}]}))
  await firstAttempt
  assert.equal(memoryRows(arrivals.at(-1).body).length,0)
  await consent(a,{action:'disable'})
  assert.equal((await ask(newChat)).content,'нет данных')
  for(const marker of [oldFact,removed,privateMarker]){
    assert.ok(!JSON.stringify([...arrivals.map(r=>r.body),...embeddingRequests,...extractionRequests,...summaryRequests]).includes(marker))
  }
  console.log('PASS: corrected own-bot fact in the actual first local request, default/disabled/foreign/over-budget/replay excluded, empty tools and unchanged stored envelope')
  await invoke('return-chat')
  for(let i=1;i<=2;i++){
    const prompt='durability stale '+i
    await invoke('send-from-form',{text:prompt,expected:'fixture '+prompt})
    await restartConfirmed(prompt,true)
    assert.deepEqual((await searchFacts('индиго')).map(f=>f.id),[color.id])
    assert.deepEqual(await compact(a,createSummary(anchor)),summary)
  }
  await invoke('dependency-settings')
  await invoke('read-report-button')
  clickConfirmation(a.botId,'-BrowserReport')
  await until(async()=>await invoke('report-result')==='На странице отчёта задач: '+testCount(a),'visible browser report count')
  capture('browser-report')
  await checkExport()
  await invoke('close-dependency-settings')
  for (const [binding,decline] of [[a,true],[a,false],[b,false]]) {
    const count=Number(testCount(binding))
    const pending=invoke('chat_read_queue_report',{binding})
    await pause(250)
    clickConfirmation(binding.botId,'-BrowserReport',...(decline?['-Decline']:[]))
    assert.equal(await pending,decline?null:count)
    if (!decline) assert.ok((await stat(join(stateDir,'browser-report-'+binding.botId))).isDirectory())
  }
  await checkAdviceAndProposal()
  console.log('PASS: offline per-bot browser reports, text advice and prompt proposals')
  console.log('PASS: installed permission window, exact request, sibling slot, restart, denial, one stored result')
  console.log('PASS: native IPC, FIFO, independent bot, empty tools, error, cancellation and ordinary session')
  } catch(e){ failures.push(e);console.error('FAIL legacy acceptance:',e.message) }
  const restartCandidate=async()=>{
    if(app.exitCode===null)execFileSync('taskkill',['/PID',String(app.pid),'/T','/F'])
    await unlink(join(notes,'ready.md')).catch(()=>{})
    app=launch()
    await until(()=>stat(join(notes,'ready.md')).then(()=>true,()=>false),'candidate restart')
  }
  const action=(section,button)=>until(()=>invoke('candidate-action',{section,button}),button)
  async function scenario(name,run){
    try{await restartCandidate();await run();console.log('PASS candidate:',name)}
    catch(e){failures.push(e);console.error('FAIL candidate:',name,e.message)}
  }
  const own='Фиалка проверочная', foreign='Фиалка соседняя', secret='sk-EXPORTEDFIXTURE999'
  const memoryAdd=(binding,text)=>invoke('chat_manual_bot_memory',{binding,operation:{kind:'add',text}})
  const section='Редакции инструкции бота'
  for(const save of [false,true])await scenario(save?'saved instruction after restart':'declined instruction after restart',async()=>{
    const before=arrivals.length
    const original=await invoke('candidate-description')
    await invoke('dependency-settings')
    await action(section,'Предложить правку описания')
    await action(section,'Принять в черновик')
    assert.equal(await invoke('candidate-description'),original)
    await action('',save?'Сохранить бота':'Отмена')
    const expected=save?'fixture '+original:original
    await until(async()=>await invoke('candidate-description')===expected)
    await restartCandidate()
    await until(async()=>await invoke('candidate-description')===expected,'restored saved description')
    assert.equal(arrivals.length,before+1,'only one proposal request across restart')
    const prompt=save?'candidate accepted':'candidate cancelled'
    await invoke('send-from-form',{text:prompt,expected:'fixture '+prompt})
    assert.equal(arrivals.length,before+2,'one user submission after restart')
    const system=arrivals.findLast(x=>x.prompt===prompt).body.messages.find(m=>m.role==='system').content
    assert.ok(system.includes('Назначение бота:\n'+expected))
    if(!save)assert.ok(!system.includes('fixture '+original))
  })
  await scenario('clock minute and pinned context',async()=>{
    await memoryAdd(a,own);await memoryAdd(b,foreign)
    await invoke('chat_memory_delivery',{binding:a,setting:{action:'enable',route:{server,model:'fixture'}}})
    const version=randomUUID(), catalog=new DatabaseSync(db)
    try{
      catalog.prepare('INSERT INTO local_text_skill_versions VALUES(?,?,1,?,?,?)').run(version,a.botId,'Candidate reference','','Own candidate skill')
      catalog.prepare('INSERT INTO text_skill_heads VALUES(?,?,?,?)').run(a.botId,'Candidate reference',version,version)
      const target=Math.ceil((Date.now()+5000)/60000)*60000
      const schedule=op=>invoke('chat_schedule',{binding:a,operation:op})
      const saved=await schedule({action:'save',minute:Math.floor(target/60000)%1440,text:'Фиалка',server,model:'fixture',context:{system:'Candidate instruction',selectedVersion:version,memorySearch:{memoryLimit:768,inputLimit:5400}}})
      assert.equal(saved.next,target/1000)
      await pause(Math.max(0,target-Date.now()))
      await until(()=>arrivals.some(x=>x.prompt==='Фиалка'),'real minute request')
      await pause(16000)
      const requests=arrivals.filter(x=>x.prompt==='Фиалка')
      assert.equal(requests.length,1)
      const body=JSON.stringify(requests[0].body)
      for(const expected of [own,'Own candidate skill','Candidate instruction'])assert.ok(body.includes(expected))
      assert.ok(!body.includes(foreign))
      assert.equal(catalog.prepare("SELECT count(*) n FROM tasks WHERE request_id GLOB ?").get('schedule-'+saved.revision+'-*').n,1)
      await schedule({action:'disable',revision:saved.revision})
      await invoke('chat_acknowledge_result',{binding:a,request:'schedule-'+saved.revision+'-'+saved.next})
    }finally{catalog.close()}
  })
  await scenario('reviewed bot JSON saved',async()=>{
    const marker='Экспортная фикстура', other='Соседняя экспортная фикстура'
    await memoryAdd(a,marker);await memoryAdd(b,other)
    const mem=new DatabaseSync(join(stateDir,'memory-'+a.botId+'.sqlite3'))
    try{mem.prepare('INSERT INTO facts VALUES(?,?,?,?)').run(randomUUID(),secret,secret,a.chatId)}finally{mem.close()}
    await invoke('dependency-settings')
    await action('Экспорт бота','Просмотреть экспорт бота')
    await until(()=>invoke('visible-text',{text:marker}))
    execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/capture-queue-window.ps1'),String(app.pid),resolve('src-tauri/target/candidate-export.png')])
    await action('Экспорт бота','Подтвердить и сохранить JSON')
    execFileSync('powershell.exe',['-NoProfile','-File',resolve('../tests/save-report-fixture.ps1'),String(app.pid),fixture,'-BotExport'])
    await until(()=>invoke('visible-text',{text:'Экспорт бота записан.'}))
    const raw=await readFile(join(fixture,'verified-bot.json'),'utf8'), doc=JSON.parse(raw)
    assert.equal(doc.format,'simple-harness.bot');assert.equal(doc.settings.name,'Test')
    assert.equal(doc.settings.description,await invoke('candidate-description'))
    assert.ok(doc.memory.includes(marker) && !raw.includes(other) && !raw.includes(secret))
  })
  if(failures.length)throw new AggregateError(failures,'Installed acceptance failures')
} }catch(error){
  console.error('Native stages:',{exit:app.exitCode,
    profileCreated:await stat(notes).then(()=>true,()=>false),
    webviewCreated:await stat(join(fixture,'webview')).then(()=>true,()=>false),
    modelCallCount:arrivals.length})
  execFileSync('powershell.exe',['-NoProfile','-Command',`
    Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
    $proc=Get-Process -Id ${app.pid}
    Write-Host "Window:" $proc.MainWindowTitle $proc.Responding
    $root=[System.Windows.Automation.AutomationElement]::FromHandle($proc.MainWindowHandle)
    $tree=$root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
    $tree | Select-Object -First 60 | ForEach-Object { Write-Host $_.Current.ControlType.ProgrammaticName $_.Current.Name }
    Get-CimInstance Win32_Process -Filter "ParentProcessId=${app.pid}" | ForEach-Object {Write-Host "Child:" $_.Name}
  `],{stdio:'inherit'})
  throw error
}finally{
  app.kill()
  model.closeAllConnections()
  model.close()
}
