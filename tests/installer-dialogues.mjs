// Drive production builds through Windows accessibility using a loopback model fixture.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { createServer } from 'node:http'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const [phase, executable, work] = process.argv.slice(2)
assert.ok(process.env.GITHUB_ACTIONS === 'true' && process.env.RUNNER_ENVIRONMENT === 'github-hosted' &&
  process.env.RUNNER_OS === 'Windows', 'Requires a disposable Windows release runner')
const server = createServer(async (req, res) => {
  for await (const _ of req) { /* consume the local fixture request */ }
  res.setHeader('content-type','application/json')
  if (req.url === '/v1/models') return res.end(JSON.stringify({data:[{id:'upgrade-fixture'}]}))
  if (req.url === '/v1/chat/completions') return res.end(JSON.stringify({choices:[{message:{content:'Ответ до обновления'}}]}))
  res.writeHead(404).end()
})
server.listen(0, '127.0.0.1')
await once(server, 'listening')
const endpoint = 'http://127.0.0.1:' + server.address().port
const env = {...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--force-renderer-accessibility'}
if (phase === 'clean') env.WEBVIEW2_USER_DATA_FOLDER = join(work,'clean-webview')
const app = spawn(executable, [], {cwd:dirname(executable), windowsHide:true, stdio:'ignore', env})
const exited = once(app,'exit')
try {
  const script = fileURLToPath(new URL('./installer-dialogues.ps1', import.meta.url))
  const driver = spawn('pwsh.exe', ['-NoProfile','-NonInteractive','-File',script,'-AppId',String(app.pid),'-Phase',phase,'-Endpoint',endpoint],
    {windowsHide:true,stdio:'inherit'})
  const [status] = await once(driver,'exit')
  assert.equal(status,0,'Installed chat verification failed during '+phase)
  const [code] = await exited
  assert.equal(code,0,'The installed application must finish the normal exit path')
} finally {
  if (app.exitCode===null && app.signalCode===null) app.kill()
  await exited
  server.closeAllConnections()
  await new Promise(resolve=>server.close(resolve))
}
