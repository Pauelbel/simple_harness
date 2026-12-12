// The host supplies a private profile and a count. No task text enters this process.
async function readReport(profile, count, snapshot) {
  if (snapshot === undefined && !/^\d{1,10}$/.test(count)) return 12
  let stage = 14
  let context
  let value
  try {
    const {chromium} = require('./playwright-core')
    stage = 10
    context = await chromium.launchPersistentContext(profile, {
      // The GUI host starts this helper without a console. Context cleanup is explicit below.
      handleSIGINT:false, handleSIGTERM:false, handleSIGHUP:false,
      channel:'msedge', chromiumSandbox:true, headless:true, offline:true,
      acceptDownloads:false, serviceWorkers:'block', javaScriptEnabled:false,
      args:['--disable-extensions','--disable-background-networking','--disable-sync',
        '--disable-component-update','--no-first-run','--host-resolver-rules=MAP * ~NOTFOUND',
        '--proxy-server=http://127.0.0.1:0'],
      timeout:15000
    })
    stage = 11
    await context.route('**/*', route => route.abort())
    const page = await context.newPage()
    const session = await context.newCDPSession(page)
    const {frameTree} = await session.send('Page.getFrameTree')
    // Operate on the DOM through the debugging pipe. Page scripts stay disabled.
    const text = snapshot ?? count
    const escaped = text.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;')
    await session.send('Page.setDocumentContent', {
      frameId:frameTree.frame.id,
      html:'<meta http-equiv="Content-Security-Policy" content="default-src &#39;none&#39;"><main><h1>'+(snapshot === undefined ? 'Отчёт очереди' : 'Локальный снимок страницы')+'</h1><output style="white-space:pre-wrap">'+escaped+'</output></main>'
    })
    const {root} = await session.send('DOM.getDocument')
    const {nodeId} = await session.send('DOM.querySelector', {nodeId:root.nodeId,selector:'main output'})
    const {node} = await session.send('DOM.describeNode', {nodeId,depth:1})
    stage = 12
    if (node.children?.length !== 1 || node.children[0].nodeType !== 3) return stage
    value = node.children[0].nodeValue
    if (value !== text) return stage
    if (snapshot !== undefined) value = await page.screenshot({type:'png',timeout:5000})
  } catch (error) {
    if (stage === 10 && /distribution.*not found/i.test(error.message)) return 15
    if (stage === 10 && /closed|exited/i.test(error.message)) return 16
    if (stage === 10 && /timeout/i.test(error.message)) return 17
    return stage
  } finally {
    if (context) await context.close()
  }
  process.stdout.write(value)
  return 0
}
async function main() {
  const [, , profile, mode] = process.argv
  if (mode !== '--snapshot') return readReport(profile, mode)
  const chunks = []
  let size = 0
  for await (const chunk of process.stdin) {
    size += chunk.length
    if (size > 4096) return 12
    chunks.push(chunk)
  }
  if (!size) return 12
  let text
  try { text = new TextDecoder('utf-8',{fatal:true}).decode(Buffer.concat(chunks)) }
  catch { return 12 }
  if (text.includes('\0')) return 12
  return readReport(profile, mode, text.replace(/\r\n?/g,'\n'))
}
main().then(code=>{process.exitCode=code},()=>{process.exitCode=13})
