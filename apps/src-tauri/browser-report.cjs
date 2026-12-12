// The host supplies a private profile and a count. No task text enters this process.
async function readReport(profile, count) {
  if (!/^\d{1,10}$/.test(count)) return 12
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
    await session.send('Page.setDocumentContent', {
      frameId:frameTree.frame.id,
      html:'<meta http-equiv="Content-Security-Policy" content="default-src &#39;none&#39;"><main><h1>Отчёт очереди</h1><output>'+count+'</output></main>'
    })
    const {root} = await session.send('DOM.getDocument')
    const {nodeId} = await session.send('DOM.querySelector', {nodeId:root.nodeId,selector:'main output'})
    const {node} = await session.send('DOM.describeNode', {nodeId,depth:1})
    stage = 12
    if (node.children?.length !== 1 || node.children[0].nodeType !== 3) return stage
    value = node.children[0].nodeValue
    if (value !== count) return stage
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
readReport(process.argv[2],process.argv[3]).then(code=>{process.exitCode=code},()=>{process.exitCode=13})
