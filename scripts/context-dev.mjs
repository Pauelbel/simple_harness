import { execFile } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const script = fileURLToPath(new URL('../core/bots/compaction.py',import.meta.url))

export function planBatch(batch) {
  return new Promise((resolve,reject)=>{
    const child=execFile(process.env.HARNESS_BUILD_PYTHON || 'python',['-I','-S','-B',script],
      {timeout:8000,windowsHide:true},(error,stdout)=>error?reject(error):resolve(Number(stdout.trim())))
    child.stdin.on('error',reject)
    child.stdin.end(JSON.stringify(batch))
  })
}

function configure(server) {
  server.middlewares.use('/__msa-dev/context',async (req,res)=>{
    try {
      const host=req.headers.host
      if (req.method!=='POST' || !/^127\.0\.0\.1:\d+$/.test(host) ||
        req.headers.origin!=='http://'+host || req.headers['x-msa-dev']!=='context') {
        res.writeHead(403).end(); return
      }
      let bytes=0
      const chunks=[]
      for await (const chunk of req) {
        bytes+=chunk.length
        if(bytes>4*1024*1024) {res.writeHead(413).end();return}
        chunks.push(chunk)
      }
      const cut=await planBatch(JSON.parse(Buffer.concat(chunks).toString()))
      res.writeHead(200,{'content-type':'application/json'}).end(JSON.stringify(cut))
    } catch {res.writeHead(400).end()}
  })
}
export const contextDevTransport = () => ({
  name:'context-planner',configureServer:configure,configurePreviewServer:configure,
})
