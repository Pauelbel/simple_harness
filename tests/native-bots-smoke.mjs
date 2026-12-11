// Isolated native acceptance with a deterministic local provider. Never opens a visible window.
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { createServer } from 'node:http'
import { mkdtemp, mkdir, writeFile, readFile, copyFile, cp } from 'node:fs/promises'
import { randomBytes } from 'node:crypto'
import { join } from 'node:path'
import { createRequire } from 'node:module'
import { fileURLToPath } from 'node:url'
import {verifyPortablePreview} from './portable-preview-smoke.mjs'

const root=fileURLToPath(new URL('../',import.meta.url))
const apps=join(root,'apps')
const require=createRequire(join(apps,'package.json'))
const {chromium}=require('playwright-core')
const target=process.env.CARGO_TARGET_DIR
if(!target||process.platform!=='win32') throw Error('Run using check-bots-native.ps1 -Smoke on Windows.')
const id='ai.mysimple.desktop.bot-verification-'+randomBytes(8).toString('hex')
const candidate=process.argv.includes('-Candidate')
const wide=process.argv.includes('-Wide')
const cfg=candidate
  ? {identifier:'ai.mysimple.desktop.bots-next',app:{windows:[{label:'main',title:'Simple Harness [Bots Next]',width:1220,height:780,minWidth:900,minHeight:600}]}}
  : {identifier:id,app:{windows:[{label:'main',title:'Hidden bot verification',visible:false,width:wide?1220:900,height:wide?780:600}]}}
const build=spawnSync('cargo.exe',['build','--manifest-path','src-tauri/Cargo.toml','--locked','--offline','--bin','my-simple-ai','--features','tauri/custom-protocol','--target','x86_64-pc-windows-gnu','-j','2'],
  {cwd:apps,windowsHide:true,stdio:'inherit',env:{...process.env,TAURI_CONFIG:JSON.stringify(cfg)}})
if(build.status!==0) throw build.error??Error('Native build failed')
if(candidate){
  const output=join(target,'..','bots-ready-v11')
  const built=join(target,'x86_64-pc-windows-gnu','debug')
  await mkdir(output,{recursive:true})
  await copyFile(join(built,'my-simple-ai.exe'),join(output,'Simple Harness.exe'))
  await copyFile(join(built,'WebView2Loader.dll'),join(output,'WebView2Loader.dll'))
  await cp(join(built,'agent-runtime'),join(output,'agent-runtime'),{recursive:true})
  console.log('The separate preview was assembled without opening a window: '+output)
  process.exit(0)
}

if(process.env.HARNESS_TEST_PORTABLE === '1') await verifyPortablePreview(root,target,chromium)
const fixture=await mkdtemp(join(target,'bot-smoke-'))
const allowed=join(fixture,'allowed'),other=join(fixture,'outside')
await mkdir(allowed); await mkdir(other)
const note=join(allowed,'sample.txt'),outside=join(other,'secret.txt'),config=join(allowed,'settings.toml')
await writeFile(note,'FIXTURE-ALPHA')
await writeFile(config,'FIXTURE-ALPHA')
await writeFile(outside,'OUTSIDE-MARKER')
const requests=[]
const waitingForStop=Promise.withResolvers()
const cancelledRequest=Promise.withResolvers()
const recipePath=join(allowed,'count.tool.json')
const recipe={description:'Count lines',steps:[{op:'count_lines'}],example:{input:'a\nb',expected:'2'}}
const wheelUrl='https://files.pythonhosted.org/packages/45/7f/0e961cf3908bc4c1c3e027de2794f867c6c89fb4916fc7dba295a0e80a2d/boltons-25.0.0-py3-none-any.whl'
const pythonCode=`import sys
from boltons.iterutils import flatten
print("WASI-CHECK", sum(flatten([[1, 2], [3]])), sys.stdin.read())
with open("/project/sample.txt") as source, open("/output/result.txt", "w") as target:
    target.write(source.read().lower())
try:
    open(${JSON.stringify(outside)}, "rb")
except OSError:
    print("outside-closed")
`
const server=createServer(async (req,res)=>{
  res.setHeader('content-type','application/json')
  let raw=''
  for await(const chunk of req) raw+=chunk
  const body=JSON.parse(raw||'{}')
  requests.push(body)
  const prior=body.messages?.findLast(m=>m.role==='user')?.content
  const last=body.messages?.at(-1)
  let message={content:'Terminal answer'}
  const tool=(name,args)=>({tool_calls:[{id:name,type:'function',function:{name,arguments:JSON.stringify(args)}}]})
  if(body.messages?.[0]?.content?.startsWith('Обнови краткую рабочую сводку')) message={content:'Прочитаны предыдущие части, учтены решения о доступе.'}
  else if(prior==='Process thirty parts' || prior==='Stop during continuation') {
    const part=last.role==='tool' ? Number(last.tool_call_id.split('-')[1])+1 : 1
    if(prior==='Stop during continuation' && part===9) {
      res.once('close',cancelledRequest.resolve)
      waitingForStop.resolve()
      return
    }
    if(part>30) message={content:'Какой раздел включить в итоговый отчёт?'}
    else {
      message=part===9 || part===10
        ? tool('edit_file',{path:config,old:'FIXTURE-ALPHA',replacement:'Unapproved change'})
        : tool('read_file',{path:note,offset:part-1,count:1})
      message.tool_calls[0].id='part-'+part
    }
  }
  else if(prior==='/цель Verify fixture') message={content:'Проверю файл.'}
  else if(prior?.startsWith('Сверь ответ') && last.role==='user') message=tool('read_file',{path:note,offset:0,count:50})
  else if(prior==='Learn counter' && last?.role!=='tool') message=tool('write_file',{path:recipePath,content:JSON.stringify(recipe)})
  else if(prior==='Learn counter' && last.tool_call_id==='write_file') message=tool('run_text_tool',{path:recipePath,input:'p\nq\nr'})
  else if(prior==='Find counter' && last?.role!=='tool') message=tool('find_text_tools',{path:allowed,query:'count'})
  else if(prior==='Check network consent' && last?.role!=='tool') message=tool('http_request',{path:allowed,url:'https://pypi.org/pypi/boltons/25.0.0/json',method:'GET',body:'',reason:'Уточнить версию библиотеки'})
  else if(prior==='Set up sandbox' && last?.role!=='tool') message=tool('prepare_python',{path:allowed})
  else if(prior==='Install wheel' && last?.role!=='tool') message=tool('install_python_wheel',{path:allowed,url:wheelUrl,sha256:'dc9fb38bf28985715497d1b54d00b62ea866eca3938938ea9043e254a3a6ca62'})
  else if(prior==='Run Python' && last?.role!=='tool') message=tool('run_python',{path:allowed,code:pythonCode,input:'fixture',files:['sample.txt'],output:'result.txt'})
  else if(prior==='Outside tool' && last?.role!=='tool') message=tool('run_text_tool',{path:join(other,'count.tool.json'),input:'a'})
  else if(last?.role==='tool') message={content:last.content}
  else if(prior==='Read fixture') message={tool_calls:[{id:'read1',type:'function',function:{name:'read_file',
    arguments:JSON.stringify({path:note,offset:0,count:50})}}]}
  else if(prior==='Try outside') message={tool_calls:[{id:'read2',type:'function',function:{name:'read_file',
    arguments:JSON.stringify({path:outside,offset:0,count:50})}}]}
  else if(prior?.startsWith('Edit')) message={tool_calls:[{id:'edit1',type:'function',function:{name:'edit_file',
    arguments:JSON.stringify({path:prior.includes('config')?config:note,old:prior.includes('revoke')?'FIXTURE-BETA':'FIXTURE-ALPHA',replacement:'FIXTURE-BETA'})}}]}
  if (body.stream && !body.tools?.length) {
    res.setHeader('content-type','text/event-stream')
    const chunk=JSON.stringify({choices:[{delta:{content:'Ответ обычного сеанса'}}]})
    return res.end('data: '+chunk+'\n\ndata: [DONE]\n\n')
  }
  return res.end(JSON.stringify({choices:[{message}]}))
})
const listen=s=>new Promise(resolve=>s.listen(0,'127.0.0.1',resolve))
const close=s=>new Promise(resolve=>s.close(resolve))
const pause=ms=>new Promise(resolve=>setTimeout(resolve,ms))
await listen(server)
const reserve=createServer()
await listen(reserve)
const debug=reserve.address().port
await close(reserve)
const app=spawn(join(target,'x86_64-pc-windows-gnu/debug/my-simple-ai.exe'),[],{cwd:apps,windowsHide:true,stdio:'ignore',env:{
  ...process.env,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-address=127.0.0.1 --remote-debugging-port='+debug,
}})
let browser
try {
  const end=Date.now()+20000
  while(!browser && Date.now()<end){
    if(app.exitCode!==null)throw Error('Native app exited: '+app.exitCode)
    try{browser=await chromium.connectOverCDP('http://127.0.0.1:'+debug,{timeout:800})}catch{await pause(150)}
  }
  assert.ok(browser,'WebView2 did not connect')
  const context=browser.contexts()[0]
  const page=context.pages()[0]??await context.waitForEvent('page',{timeout:5000})
  await page.waitForURL(u=>u.hostname==='tauri.localhost')
  const notesRoot = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke('get_notes_root'))
  assert.equal(notesRoot, join(process.env.APPDATA, id, 'preview-notes'))
  page.setDefaultTimeout(5000)
  await page.getByRole('button',{name:'Настройки',exact:true}).click()
  assert.equal(await page.getByRole('button',{name:'Подключить из файла',exact:true}).count(),0)
  assert.equal(await page.getByRole('heading',{name:'Расширения',exact:true}).count(),0)
  const rejected = await page.evaluate(async () => {
    try { await window.__TAURI_INTERNALS__.invoke('release_install_file',{source:'{}'}); return '' }
    catch (error) { return String(error) }
  })
  assert.match(rejected,/not found|unknown|не найден/i)
  const bot='00000000-0000-0000-0000-000000000001'
  await page.evaluate(({bot,port})=>{
    localStorage.setItem('simple-harness.model.v1',JSON.stringify({server:'http://127.0.0.1:'+port,model:'fixture'}))
    localStorage.setItem('simple-harness.skills.v1',JSON.stringify({items:[{id:'long',name:'Проверка длинного сценария с подробным названием',description:'',body:'Check.'}]}))
    localStorage.setItem('simple-harness.dialogues.v2',JSON.stringify({bots:[{id:bot,name:'qa',title:'QA bot',description:'Use tools.',memoryEnabled:false}],
      chats:[{id:'chat',botId:bot,skill:'auto',temperature:0.7,images:[],draft:'',messages:[]}],current:'chat'}))
  },{bot,port:server.address().port})
  await page.reload()
  const botRow=page.getByRole('button',{name:'QA bot',exact:true})
  await botRow.waitFor()
  await page.getByRole('button',{name:'Настройки бота: QA bot',exact:true}).click()
  const editor=page.getByRole('dialog',{name:'Настройки бота',exact:true})
  assert.equal(await editor.evaluate(el=>el.querySelector('textarea').rows===13 && el.scrollHeight<=el.clientHeight+1 && getComputedStyle(el.querySelector('form')).overflowY==='visible'),true)
  await editor.getByText('Дополнительные настройки',{exact:true}).click()
  await editor.getByText('Файлы и разрешения',{exact:true}).waitFor()
  await editor.getByText('Дополнительные настройки',{exact:true}).click()
  await editor.getByRole('button',{name:'Планета',exact:true}).click()
  await editor.getByRole('button',{name:'Розовый',exact:true}).click()
  if(process.env.HARNESS_AVATAR_SCREENSHOT) await editor.screenshot({path:process.env.HARNESS_AVATAR_SCREENSHOT})
  await editor.getByRole('button',{name:'Сохранить бота',exact:true}).click()
  assert.equal(await botRow.locator('svg[data-avatar-shape="planet"][data-avatar-color="pink"]').count(),1)
  const errors=[]
  page.on('pageerror',error=>errors.push(error.message))
  await page.emulateMedia({reducedMotion:'reduce'})
  const shot=async name=>{
    if (process.env.HARNESS_SCREENSHOTS) await page.screenshot({path:join(process.env.HARNESS_SCREENSHOTS, name+'-'+(wide?'1220':'900')+'.png')})
  }
  for (const theme of ['light','dark']) {
    await page.getByRole('button',{name:'Настройки',exact:true}).click()
    const toggle=page.getByRole('switch',{name:'Тёмная тема',exact:true})
    if (await toggle.isChecked() !== (theme==='dark')) await toggle.click()
    await page.getByRole('button',{name:'Чат',exact:true}).click()
    await page.getByRole('button',{name:'Настройки бота: QA bot',exact:true}).click()
    for (const group of ['Форма аватара','Цвет аватара']) {
      const choices=editor.getByRole('group',{name:group}).getByRole('button')
      assert.equal(await choices.count(),10)
      for (const choice of await choices.all()) {
        await choice.click()
        assert.equal(await choice.getAttribute('aria-pressed'),'true')
      }
    }
    await page.keyboard.press('Tab')
    assert.ok(await editor.locator(':focus-visible').count())
    await shot('editor-'+theme)
    await editor.getByRole('button',{name:'Отмена',exact:true}).click()
    assert.equal(await botRow.locator('svg[data-avatar-shape="planet"][data-avatar-color="pink"]').count(),1)
    await shot('chat-'+theme)
  }
  assert.deepEqual(errors,[])
  const skillPicker=page.getByRole('combobox',{name:'Навык',exact:true})
  assert.equal(await page.locator('.skill-control > span').evaluate(el=>el.textContent==='Авто'&&el.scrollWidth<=el.clientWidth),true)
  assert.equal(await page.locator('.composer-actions').evaluate(bar=>bar.getBoundingClientRect().top>=bar.previousElementSibling.getBoundingClientRect().bottom),true)
  assert.equal(await page.locator('.composer-actions').evaluate(bar=>{
    const meter=bar.querySelector('.context-meter')?.getBoundingClientRect()
    const model=bar.querySelector('.model-picker').getBoundingClientRect()
    return !!meter && meter.top<model.bottom && meter.bottom>model.top && Math.abs(meter.right-bar.getBoundingClientRect().right)<2
  }),true)
  if(process.env.HARNESS_AUTO_SCREENSHOT) await page.screenshot({path:process.env.HARNESS_AUTO_SCREENSHOT})
  await skillPicker.click()
  assert.equal(await skillPicker.evaluate(el=>el.matches(':open')),true)
  await page.getByRole('option',{name:'Проверка длинного сценария с подробным названием',exact:true}).waitFor()
  if(process.env.HARNESS_SKILL_SCREENSHOT) await page.screenshot({path:process.env.HARNESS_SKILL_SCREENSHOT})
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Enter')
  assert.equal(await skillPicker.inputValue(),'')
  const policy=(writable,ask)=>page.evaluate(({bot,allowed,writable,ask})=>window.__TAURI_INTERNALS__.invoke('chat_save_file_policy',
    {bot,policy:{ask,roots:[{path:allowed,writable}]}}),{bot,allowed,writable,ask})
  const button=(name)=>page.getByRole('button',{name,exact:true})
  const send=async text=>{
    await page.getByLabel('Сообщение',{exact:true}).fill(text)
    await button('Отправить').click()
  }
  await policy(false,true)
  await send('Read fixture')
  await page.locator('.answer').getByText(/FIXTURE-ALPHA/).waitFor()
  assert.equal(requests.find(r=>r.tools?.length)?.temperature,0.7)
  await page.waitForFunction(()=>JSON.parse(localStorage.getItem('simple-harness.dialogues.v2')).chats[0].toolLog?.some(e=>e.callId==='read1' && e.token))
  const attachment=page.getByRole('button',{name:'Добавить вложение',exact:true})
  const beforeImage=await page.getByRole('progressbar',{name:'Использование окна контекста'}).getAttribute('value')
  await attachment.click()
  await page.getByRole('button',{name:'Прикрепить изображение',exact:true}).waitFor()
  await page.getByText('PNG, JPEG или WebP',{exact:true}).waitFor()
  if(process.env.HARNESS_COMPOSER_SCREENSHOT) await page.screenshot({path:process.env.HARNESS_COMPOSER_SCREENSHOT})
  await page.keyboard.press('Escape')
  await page.locator('input[type=file][accept*="image/png"]').setInputFiles({
    name:'sample.png',mimeType:'image/png',buffer:await readFile(join(apps,'src-tauri/icons/icon.png'))})
  await page.getByText('Вложения: 1',{exact:true}).waitFor()
  const afterImage=await page.getByRole('progressbar',{name:'Использование окна контекста'}).getAttribute('value')
  assert.ok(Number(afterImage)>Number(beforeImage))
  await page.locator('.composer .photos').getByRole('button').click()
  await page.getByText('Вложения: 1',{exact:true}).waitFor({state:'detached'})
  await send('Try outside')
  await page.locator('.answer').getByText(/не разрешены/).waitFor()
  assert.equal(await page.getByText('OUTSIDE-MARKER').count(),0)
  await policy(true,true)
  await send('Edit denied')
  await page.getByRole('dialog',{name:'Подтверждение действия бота'}).waitFor()
  await button('Отказать').click()
  await page.locator('.answer').getByText(/не подтверждено/).waitFor()
  assert.equal(await readFile(note,'utf8'),'FIXTURE-ALPHA')
  await send('Edit allowed')
  await page.getByRole('dialog',{name:'Подтверждение действия бота'}).waitFor()
  await button('Разрешить один раз').click()
  await page.locator('.answer').getByText(/Точная правка сохранена/).waitFor()
  assert.equal(await readFile(note,'utf8'),'FIXTURE-BETA')
  assert.ok(requests.some(r=>r.messages?.some(m=>m.role==='tool'&&m.tool_call_id==='read1')))
  assert.ok(requests[0].tools.every(t=>!['edit_file','write_file'].includes(t.function.name)))
  await policy(true,false)
  await send('Edit config')
  await page.getByRole('dialog',{name:'Подтверждение действия бота'}).waitFor()
  await button('Отказать').click()
  await page.waitForFunction(()=>!document.querySelector('.answer[aria-busy=true]'))
  assert.equal(await readFile(config,'utf8'),'FIXTURE-ALPHA')
  await policy(true,true)
  await send('Edit revoke')
  await page.getByRole('dialog',{name:'Подтверждение действия бота'}).waitFor()
  await policy(false,true)
  await button('Разрешить один раз').click()
  await page.waitForFunction(()=>!document.querySelector('.answer[aria-busy=true]'))
  assert.equal(await readFile(note,'utf8'),'FIXTURE-BETA')
  assert.match(await page.locator('.answer').last().innerText(),/не разрешены/)
  await policy(true,false)
  await send('Learn counter')
  await page.getByRole('dialog',{name:'Подтверждение действия бота'}).waitFor()
  await button('Разрешить один раз').click()
  await page.locator('.answer').getByText('3',{exact:true}).waitFor()
  assert.deepEqual(JSON.parse(await readFile(recipePath,'utf8')),recipe)
  await policy(false,true)
  await send('Find counter')
  await page.locator('.answer').getByText(/successful_runs.*1/).waitFor()
  await send('Outside tool')
  await page.waitForFunction(()=>!document.querySelector('.answer[aria-busy=true]') && document.querySelectorAll('.answer').length>=9)
  assert.match(await page.locator('.answer').last().innerText(),/не разрешены/)
  await send('/цель Verify fixture')
  await page.locator('.answer').last().getByText(/FIXTURE-BETA/).waitFor()
  await page.getByText('Цель чата',{exact:true}).click()
  await button('Снять цель').click()
  await button('Сеансы').click()
  await button('Новый сеанс').click()
  await send('Обычный диалог')
  await page.locator('.answer').getByText('Ответ обычного сеанса',{exact:true}).waitFor()
  const ordinary=requests.find(r=>r.messages?.some(m=>m.content==='Обычный диалог'))
  assert.ok(ordinary && !ordinary.tools?.length)
  assert.doesNotMatch(JSON.stringify(ordinary.messages),/Use tools/)
  await button('Боты').click()
  await botRow.click()
  const tab = button('Вкладка: Read fixture')
  await tab.press('Shift+F10')
  await page.getByRole('menuitem',{name:'Удалить чат'}).click()
  await page.getByRole('dialog',{name:'Удаление диалога'}).getByRole('button',{name:'Отмена'}).click()
  await tab.waitFor()
  await policy(true,false)
  await send('Check network consent')
  const approval=page.getByRole('dialog',{name:'Подтверждение действия бота'})
  await approval.getByText(/GET https:\/\/pypi.org/).waitFor()
  await button('Отказать').click()
  await page.locator('.answer').last().getByText(/не подтверждено/).waitFor()
  await send('Process thirty parts')
  await approval.getByText(/Unapproved change/).waitFor()
  await button('Отказать').click()
  await page.locator('.answer').last().getByText('Какой раздел включить в итоговый отчёт?').waitFor({timeout:30000})
  const parts=requests.filter(r=>r.messages?.findLast(m=>m.role==='user')?.content==='Process thirty parts')
  assert.equal(parts.length,31)
  assert.ok(parts.every(r=>r.tools?.length && r.messages.length<=54))
  assert.ok(parts.some(r=>r.messages.some(m=>m.content?.startsWith('Сводка работы по текущей задаче:'))))
  assert.equal(await readFile(config,'utf8'),'FIXTURE-ALPHA')
  if (process.env.HARNESS_VERIFY_PYTHON === '1') {
    for (const [task,preview,expected] of [
      ['Set up sandbox','python.org/ftp/python','Изолированный Python готов'],
      ['Install wheel','boltons-25.0.0-py3-none-any.whl','Добавлена библиотека'],
    ]) {
      await send(task)
      assert.ok((await approval.locator('pre').innerText()).includes(preview))
      await button('Разрешить один раз').click()
      await page.waitForFunction(()=>!document.querySelector('.answer[aria-busy=true]'),{},{timeout:240000})
      assert.match(await page.locator('.answer').last().innerText(),new RegExp(expected))
    }
    await send('Run Python')
    await approval.getByText(/fixture-beta/).waitFor({timeout:120000})
    await button('Разрешить один раз').click()
    await page.locator('.answer').last().getByText(/WASI-CHECK 6 fixture.*outside-closed/).waitFor({timeout:120000})
    assert.equal(await readFile(join(allowed,'result.txt'),'utf8'),'fixture-beta')
    await send('Check network consent')
    await approval.getByText(/GET https:\/\/pypi.org/).waitFor()
    await button('Разрешить один раз').click()
    await page.waitForFunction(()=>!document.querySelector('.answer[aria-busy=true]'),{},{timeout:45000})
    assert.match(await page.locator('.answer').last().innerText(),/Внешние данные.*boltons/s)
  }
  await send('Stop during continuation')
  const timeout=AbortSignal.timeout(30000)
  const expired=new Promise((_,reject)=>timeout.addEventListener('abort',()=>reject(timeout.reason),{once:true}))
  await Promise.race([waitingForStop.promise,expired])
  await button('Остановить ответ').click()
  await Promise.race([cancelledRequest.promise,expired])
  await page.waitForFunction(()=>!document.querySelector('.answer[aria-busy=true]'))
  assert.equal(requests.filter(r=>r.messages?.findLast(m=>m.role==='user')?.content==='Stop during continuation').length,9)
  console.log('Native: scoped read, outside denial, edit decision, protected config and revocation passed.')
} finally {
  if(app.exitCode===null && app.signalCode===null)app.kill()
  if(browser) await browser.close().catch(()=>{})
  server.closeAllConnections()
  await close(server)
}
