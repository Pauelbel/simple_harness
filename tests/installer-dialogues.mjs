// Exercise the installed WebView and the files that survive an NSIS update on a disposable runner.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { createServer } from 'node:http'
import { createRequire } from 'node:module'
import { dirname, join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

const [phase, executable, work] = process.argv.slice(2)
assert.ok(process.env.GITHUB_ACTIONS === 'true' && process.env.RUNNER_ENVIRONMENT === 'github-hosted' &&
  process.env.RUNNER_OS === 'Windows', 'Requires a disposable Windows release runner')
assert.ok(['clean','seed','before','upgrade','relaunch'].includes(phase))
const require = createRequire(new URL('../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const question = 'История проверки обновления'
const reply = 'Ответ до обновления'
const ordinaryDraft = 'Неотправленный текст сеанса'
const botDraft = 'Неотправленный текст бота'
const listen = async server => {
  server.listen(0,'127.0.0.1')
  await once(server,'listening')
  return server.address().port
}
const server = createServer(async (req,res) => {
  for await (const _ of req) { /* consume the local fixture request */ }
  res.setHeader('content-type','application/json')
  if (req.url === '/v1/models') return res.end(JSON.stringify({data:[{id:'upgrade-fixture'}]}))
  if (req.url === '/v1/chat/completions') return res.end(JSON.stringify({choices:[{message:{content:reply}}]}))
  res.writeHead(404).end()
})
const modelPort = await listen(server)
const reservation = createServer()
const port = await listen(reservation)
await new Promise(resolve => reservation.close(resolve))
const child = spawn(executable,[],{cwd:dirname(executable),windowsHide:true,stdio:'ignore',env:{...process.env,
  WEBVIEW2_USER_DATA_FOLDER:join(work,phase==='clean'?'clean-webview':'upgrade-webview'),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--force-renderer-accessibility --remote-debugging-address=127.0.0.1 --remote-debugging-port='+port,
}})
const exited = once(child,'exit')
let browser
try {
  const deadline = Date.now()+30000
  while (!browser && Date.now()<deadline) {
    assert.equal(child.exitCode,null,'Installed process exited before startup')
    try { browser=await chromium.connectOverCDP('http://127.0.0.1:'+port,{timeout:700}) }
    catch { await sleep(200) }
  }
  assert.ok(browser,'Installed WebView2 inspection unavailable for '+phase)
  const context=browser.contexts()[0]
  const page=context.pages()[0] ?? await context.waitForEvent('page',{timeout:10000})
  await page.waitForURL(url=>url.hostname==='tauri.localhost')
  page.setDefaultTimeout(12000)
  const button=name=>page.getByRole('button',{name,exact:true})
  const input=page.getByRole('textbox',{name:'Сообщение',exact:true})
  await input.waitFor()
  if (phase==='clean') {
    await button('Новый сеанс').waitFor()
    assert.equal(await input.inputValue(),'')
    await button('Боты').click()
    await page.getByText('Ботов пока нет.',{exact:true}).waitFor()
    await button('Заметки').click()
    await button('Новая заметка').waitFor()
  } else {
    if (phase==='seed') {
      await button('Выбрать модель').click()
      await page.getByLabel('Адрес сервера',{exact:true}).fill('http://127.0.0.1:'+modelPort)
      await button('Найти модели').click()
      await page.getByRole('combobox',{name:'Модель',exact:true}).selectOption('upgrade-fixture')
      await button('Готово').click()
      await input.fill(question)
      await button('Отправить').click()
      await page.locator('.answer').getByText(reply,{exact:true}).waitFor()
      await input.fill(ordinaryDraft)
    }
    if (phase==='upgrade' || phase==='relaunch') {
      await button('Сеансы').click()
      await page.locator('.history-list').getByRole('button',{name:question,exact:true}).click()
    }
    await page.locator('.question').filter({hasText:question}).waitFor()
    await page.locator('.answer').getByText(reply,{exact:true}).waitFor()
    assert.equal(await input.inputValue(),ordinaryDraft)
    if (phase==='upgrade' || phase==='relaunch') {
      await button('Боты').click()
      if (phase==='upgrade') {
        await button('Создать бота').click()
        const dialog=page.getByRole('dialog',{name:'Новый бот'})
        await dialog.getByLabel('Имя',{exact:true}).fill('qa')
        await dialog.getByLabel('Заголовок',{exact:true}).fill('Проверка миграции')
        await dialog.getByLabel('Описание',{exact:true}).fill('Изолированный тест')
        await dialog.getByRole('button',{name:'Создать бота',exact:true}).click()
        assert.equal(await input.inputValue(),'')
        await input.fill(botDraft)
      } else await button('Проверка миграции').click()
      assert.equal(await input.inputValue(),botDraft)
      assert.equal(await page.locator('.question,.answer').count(),0)
      const tab=button('Вкладка: '+botDraft)
      assert.equal((await tab.innerText()).trim(),botDraft)
      assert.match(await tab.getAttribute('title'),/Проверка миграции/)
      assert.equal(await tab.locator('svg[data-avatar-shape]').count(),1)
      await button('Вкладка: '+question).click()
      assert.equal(await input.inputValue(),ordinaryDraft)
      await page.locator('.answer').getByText(reply,{exact:true}).waitFor()
    }
  }
  // The native tray sends this event to persist edits and quit the application.
  await page.evaluate(()=>window.__TAURI_INTERNALS__.invoke('plugin:event|emit_to',{
    target:{kind:'AnyLabel',label:'main'},event:'exit-requested',payload:null,
  })).catch(error=>{ if (!/closed|destroyed/i.test(String(error))) throw error })
  for(let i=0;i<100 && child.exitCode===null;i++) await sleep(100)
  assert.equal(child.exitCode,0,'The installed app must finish the normal exit path')
  console.log('Installed application passed '+phase)
} finally {
  if (child.exitCode===null && child.signalCode===null) child.kill()
  await exited
  await browser?.close().catch(()=>{})
  server.closeAllConnections()
  await new Promise(resolve=>server.close(resolve))
}
