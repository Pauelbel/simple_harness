// Isolated transport prototype. No Tauri command or model can invoke it.
import assert from 'node:assert/strict'
import {createServer} from 'node:http'
import {createRequire} from 'node:module'
import {test} from 'node:test'

const require=createRequire(new URL('../apps/package.json',import.meta.url))
const {request}=require('playwright-core')

test('two local read grants isolate cookies and stop redirects before the next request',async t=>{
  const visits=[]
  let redirect=false
  const server=createServer((req,res)=>{
    visits.push({method:req.method,path:req.url,cookie:req.headers.cookie})
    if(req.url==='/report' && redirect){
      res.writeHead(302,{Location:'/private'})
    }else{
      res.setHeader('Set-Cookie','session=fixture-'+visits.length+'; HttpOnly; SameSite=Strict')
    }
    res.end('fixture')
  })
  await new Promise((resolve,reject)=>server.once('error',reject).listen(0,'127.0.0.1',resolve))
  t.after(()=>new Promise(resolve=>server.close(resolve)))
  const grant='http://127.0.0.1:'+server.address().port+'/report'
  async function createReader(){
    const profile=await request.newContext()
    t.after(()=>profile.dispose())
    return async address=>{
      if(address!==grant)throw Error('address denied')
      const result=await profile.get(grant,{maxRedirects:0,timeout:3000})
      try{
        if(result.status()!==200)throw Error('response denied')
        return (await result.text())==='fixture'
      }finally{await result.dispose()}
    }
  }
  const first=await createReader()
  const second=await createReader()
  assert.equal(await first(grant),true)
  assert.equal(await second(grant),true)
  assert.equal(await first(grant),true)
  assert.equal(await second(grant),true)
  assert.deepEqual(visits.map(v=>v.cookie),[undefined,undefined,'session=fixture-1','session=fixture-2'])
  await assert.rejects(first(grant.replace('/report','/private')),/address denied/)
  redirect=true
  await assert.rejects(first(grant),/response denied/)
  assert.deepEqual(visits.map(v=>[v.method,v.path]),Array(5).fill(['GET','/report']))
})

test('installed report entry point rejects an address before loading the browser',async()=>{
  const {execFile}=await import('node:child_process')
  const {promisify}=await import('node:util')
  const {fileURLToPath}=await import('node:url')
  const helper=fileURLToPath(new URL('../apps/src-tauri/browser-report.cjs',import.meta.url))
  // The adjacent packaged browser runtime is absent here. Reaching its load
  // would return stage 14 rather than the input rejection stage.
  await assert.rejects(promisify(execFile)(process.execPath,[helper,'unused-fixture-profile','http://127.0.0.1:1/report']),error=>{
    assert.equal(error.code,12)
    assert.equal(error.stdout,'')
    return true
  })
})

test('offline snapshot rejects oversized or invalid UTF-8 before Edge loads',async()=>{
  const {spawn}=await import('node:child_process')
  const {fileURLToPath}=await import('node:url')
  const helper=fileURLToPath(new URL('../apps/src-tauri/browser-report.cjs',import.meta.url))
  for(const data of [Buffer.alloc(4097,65),Buffer.from([255]),Buffer.from([0]),Buffer.alloc(0)]){
    const child=spawn(process.execPath,[helper,'unused-fixture-profile','--snapshot'])
    const output=[]
    child.stdout.on('data',chunk=>output.push(chunk))
    const exit=new Promise((resolve,reject)=>child.once('error',reject).once('close',resolve))
    child.stdin.end(data)
    assert.equal(await exit,12)
    assert.equal(Buffer.concat(output).length,0)
  }
})
