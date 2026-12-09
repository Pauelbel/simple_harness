import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { test } from 'node:test'
import { pathToFileURL } from 'node:url'

const require = createRequire(new URL('../../apps/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const { preview } = await import(pathToFileURL(require.resolve('vite')).href)

test('open pickers are themed in both modes and preserve native keyboard selection', async t => {
  const server = await preview({preview:{host:'127.0.0.1',port:0}})
  t.after(()=>server.close())
  const browser = await chromium.launch({channel:'msedge'})
  t.after(()=>browser.close())
  const page = await browser.newPage({viewport:{width:900,height:600},reducedMotion:'reduce'})
  await page.addInitScript(()=>{
    const bots=[{id:'a',name:'QA',title:'QA-помощник',description:'QA',memoryEnabled:false},{id:'b',name:'Python',title:'Помощник по Python',description:'Python',memoryEnabled:false}]
    localStorage.setItem('simple-harness.dialogues.v2',JSON.stringify({bots,current:'a',
      chats:[{id:'a',botId:'a',images:[],draft:'',skill:'auto',messages:[]}]}))
  })
  await page.goto('http://127.0.0.1:'+server.httpServer.address().port)
  const skill=page.getByRole('combobox',{name:'Навык',exact:true})
  const picker = el => {
    const style=getComputedStyle(el,'::picker(select)')
    return {appearance:style.appearance,radius:style.borderRadius,background:style.backgroundColor,
      surface:getComputedStyle(el).getPropertyValue('--surface').trim(),open:el.matches(':open'),transition:style.transitionDuration}
  }
  for (const mode of ['dark','light']) {
    if (mode==='light') {
      await page.getByRole('button',{name:'Настройки',exact:true}).click()
      await page.getByRole('switch',{name:'Тёмная тема',exact:true}).click()
      await page.getByRole('button',{name:'Чат',exact:true}).click()
    }
    await skill.click()
    const shown=await skill.evaluate(picker)
    assert.equal(shown.appearance,'base-select')
    assert.equal(shown.radius,'9px')
    assert.equal(shown.open,true)
    assert.equal(shown.transition,'0s')
    assert.equal(shown.background,'rgb('+shown.surface.slice(1).match(/../g).map(x=>parseInt(x,16)).join(', ')+')')
    if(mode==='light'&&process.env.HARNESS_DROPDOWN_SCREENSHOT) {
      await page.screenshot({path:process.env.HARNESS_DROPDOWN_SCREENSHOT,clip:{x:0,y:60,width:295,height:440}})
    }
    await page.keyboard.press('Escape')
    assert.equal((await skill.evaluate(picker)).open,false)
  }
  await skill.focus()
  await page.keyboard.press('Space')
  assert.equal((await skill.evaluate(picker)).open,true)
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Enter')
  assert.equal(await skill.inputValue(),'')
  const temperature=page.getByRole('combobox',{name:'Температура',exact:true})
  await temperature.click()
  assert.equal((await temperature.evaluate(picker)).open,true)
  await page.keyboard.press('Escape')
})