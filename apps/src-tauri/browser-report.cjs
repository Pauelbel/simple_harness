// The Rust host supplies a private profile path and a numeric count only.
// The document is built here and accepts neither URLs nor markup from the caller.
const {chromium}=require('./playwright-core')
async function readReport(profile, count) {
  if (!/^\d{1,10}$/.test(count)) throw Error('Invalid count')
  const context=await chromium.launchPersistentContext(profile,{
    channel:'msedge',chromiumSandbox:true,headless:true,offline:true,
    acceptDownloads:false,serviceWorkers:'block',javaScriptEnabled:false,
    args:['--disable-extensions','--disable-background-networking','--disable-sync',
      '--disable-component-update','--no-first-run','--host-resolver-rules=MAP * ~NOTFOUND',
      '--proxy-server=http://127.0.0.1:0'],
    timeout:15000
  })
  try {
    await context.route('**/*',route=>route.abort())
    const page=await context.newPage()
    await page.setContent('<meta http-equiv="Content-Security-Policy" content="default-src &#39;none&#39;"><main><h1>Отчёт очереди</h1><output>'+count+'</output></main>')
    const value=await page.locator('main output').textContent({timeout:3000})
    if(value!==count)throw Error('Report mismatch')
    process.stdout.write(value)
  } finally {await context.close()}
}
readReport(process.argv[2],process.argv[3]).catch(()=>{process.exitCode=1})
