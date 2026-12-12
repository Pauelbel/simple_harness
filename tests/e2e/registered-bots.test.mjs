import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { pathToFileURL } from 'node:url'
import { test } from 'node:test'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

test('desktop form retains the IDs returned by the native registration commands', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(() => server.close())
  const browser = await chromium.launch(process.env.HARNESS_CHROMIUM
    ? {executablePath:process.env.HARNESS_CHROMIUM} : {channel:'msedge'})
  t.after(() => browser.close())
  const page = await browser.newPage({userAgent:'Mozilla/5.0 (Windows NT 10.0; Win64; x64)', viewport:{width:1100,height:750}})
  const button = name => page.getByRole('button',{name,exact:true})
  await page.addInitScript(()=>localStorage.setItem('simple-harness.model.v1',JSON.stringify({server:'http://127.0.0.1:11434',model:'fixture'})))
  await page.goto('http://127.0.0.1:' + server.httpServer.address().port)
  await button('Боты').click()
  await button('Создать бота').click()
  const modal = page.getByRole('dialog',{name:'Новый бот'})
  await modal.getByLabel('Имя',{exact:true}).fill('Тест')
  await modal.getByLabel('Заголовок',{exact:true}).fill('Проверка привязки')
  await modal.getByLabel('Описание',{exact:true}).fill('Изолированный профиль')
  await page.evaluate(() => {
    window.isTauri = true
    let cancelled = false
    window.__TAURI_INTERNALS__ = {invoke:async (cmd,args) => {
      if (cmd === 'chat_register_new_bot') {
        if (!cancelled) { cancelled=true; return null }
        return {botId:'fixture-bot',chatId:'fixture-first'}
      }
      if (cmd === 'chat_register_sibling' && args.existing.botId==='fixture-bot' && args.existing.chatId==='fixture-first')
        return {botId:'fixture-bot',chatId:'fixture-second'}
      if (cmd === 'chat_displayed_turns' && args.binding.botId==='fixture-bot' && ['fixture-first','fixture-second'].includes(args.binding.chatId)) return []
      if (cmd === 'chat_registered_text' && args.binding.chatId==='fixture-second' && args.binding.botId==='fixture-bot' &&
          args.messages.at(-1)?.content==='Проверка текстового профиля' && args.model==='fixture')
        return {content:'Тестовый ответ получен'}
      throw Error('Unexpected command: '+cmd)
    }}
  })
  await modal.getByRole('button',{name:'Создать бота'}).click()
  await modal.getByText('Основная папка не выбрана. Бот не создан.').waitFor()
  await modal.getByRole('button',{name:'Создать бота'}).click()
  await modal.waitFor({state:'hidden'})
  await page.getByRole('textbox',{name:'Сообщение',exact:true}).fill('Первый тестовый чат')
  await button('Новый чат бота').click()
  await page.waitForFunction(() => JSON.parse(localStorage.getItem('simple-harness.dialogues.v2')).current==='fixture-second')
  const history=await page.evaluate(()=>JSON.parse(localStorage.getItem('simple-harness.dialogues.v2')))
  assert.deepEqual(history.bots.map(b=>[b.id,b.registeredChatId]),[['fixture-bot','fixture-first']])
  assert.deepEqual(history.chats.filter(c=>c.botId==='fixture-bot').map(c=>c.id).sort(),['fixture-first','fixture-second'])
  await page.getByRole('textbox',{name:'Сообщение',exact:true}).fill('Проверка текстового профиля')
  await button('Отправить').click()
  await page.getByText('Тестовый ответ получен',{exact:true}).waitFor()
  if (process.env.HARNESS_BINDING_SCREENSHOT) await page.screenshot({path:process.env.HARNESS_BINDING_SCREENSHOT})
})
