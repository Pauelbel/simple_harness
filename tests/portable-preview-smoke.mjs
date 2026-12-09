// Test the paths and files of the distributable, not the Cargo output directory.
import assert from 'node:assert/strict'
import {spawnSync} from 'node:child_process'
import {createServer} from 'node:http'
import {copyFile,cp,mkdir,mkdtemp,readFile} from 'node:fs/promises'
import {join} from 'node:path'

const pause=ms=>new Promise(resolve=>setTimeout(resolve,ms))
export async function verifyPortablePreview(root,target,chromium){
  const launcher=join(root,'open-bots-preview.bat')
  const body=await readFile(launcher,'utf8')
  const version=body.match(/set "NEW=.*?(bots-ready-v\d+)"/)?.[1]
  assert.ok(version,'Preview folder is missing from the BAT')
  const stage=await mkdtemp(join(target,'portable preview '))
  const starter=join(stage,'open-bots-preview.bat')
  const out=join(stage,'apps','src-tauri','target',version)
  const built=join(target,'x86_64-pc-windows-gnu','debug')
  const exe=join(out,'Simple Harness.exe')
  await mkdir(out,{recursive:true})
  await copyFile(launcher,starter)
  await copyFile(join(built,'my-simple-ai.exe'),exe)
  await copyFile(join(built,'WebView2Loader.dll'),join(out,'WebView2Loader.dll'))
  await cp(join(built,'agent-runtime'),join(out,'agent-runtime'),{recursive:true})
  const reserve=createServer()
  await new Promise(resolve=>reserve.listen(0,'127.0.0.1',resolve))
  const port=reserve.address().port
  await new Promise((resolve,reject)=>reserve.close(e=>e?reject(e):resolve()))
  const debug='http://127.0.0.1:'+port
  const system32=join(process.env.SystemRoot,'System32')
  const run=(command,extra={},quiet=false)=>spawnSync(join(system32,'WindowsPowerShell','v1.0','powershell.exe'),
    ['-NoProfile','-NonInteractive','-Command',command],{cwd:system32,windowsHide:true,encoding:'utf8',timeout:20000,stdio:quiet?'ignore':'pipe',
      env:{...process.env,HARNESS_STAGE_LAUNCHER:starter,HARNESS_STAGE_EXE:exe,...extra}})
  const pid=()=>Number(run("(Get-Process -Name 'Simple Harness' -ErrorAction SilentlyContinue | Where-Object Path -eq $env:HARNESS_STAGE_EXE | Select-Object -First 1).Id").stdout?.trim()||0)
  let previous=0
  try {
    for(let pass=0;pass<2;pass++){
      const boot=run('& $env:HARNESS_STAGE_LAUNCHER',{
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-address=127.0.0.1 --remote-debugging-port='+port,
      },true)
      assert.equal(boot.status,0,boot.error?.message ?? boot.stderr ?? 'BAT did not return normally')
      let browser
      const until=Date.now()+15000
      while(!browser&&Date.now()<until){
        try{browser=await chromium.connectOverCDP(debug,{timeout:500})}catch{await pause(150)}
      }
      assert.ok(browser,'The staged BAT did not start a WebView2 window')
      const context=browser.contexts()[0]
      const page=context.pages()[0]??await context.waitForEvent('page',{timeout:5000})
      await page.getByRole('button',{name:'Новый сеанс',exact:true}).waitFor({timeout:5000})
      const current=pid()
      assert.ok(current>0&&current!==previous,'The staged executable did not start a new process')
      previous=current
      void page.evaluate(()=>window.__TAURI_INTERNALS__.invoke('close_window',{quit:true})).catch(()=>{})
      for(let tries=0;tries<15&&pid();tries++)await pause(120)
      assert.equal(pid(),0,'The staged preview did not exit normally')
      await browser.close().catch(()=>{})
    }
    console.log('Portable: original BAT from System32, isolated package with spaces, normal exit and relaunch passed.')
  } finally {
    if(pid())run("Get-Process -Name 'Simple Harness' -ErrorAction SilentlyContinue | Where-Object Path -eq $env:HARNESS_STAGE_EXE | Stop-Process")
  }
}