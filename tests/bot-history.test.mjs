import assert from 'node:assert/strict'
import { test } from 'node:test'
import { readBotHistory, botHistoryKey, legacyHistoryKey, botFields } from '../apps/src/lib/bot-history.ts'

const storage = (v1, v2) => ({getItem: key => key === botHistoryKey ? v2 ?? null : key === legacyHistoryKey ? v1 ?? null : null})
const chat = (id, draft = '') => ({id, draft, images:[], skill:'auto', messages:[]})
test('new profile has no principal bot; legacy data is imported once without losing content', () => {
  assert.deepEqual(readBotHistory(storage()), {bots:[], chats:[], current:''})
  assert.deepEqual(readBotHistory(storage(JSON.stringify({chats:[chat('blank')]}))).bots, [])
  const raw = JSON.stringify({current:'two', chats:[chat('one','черновик'), chat('two')]})
  const migrated = readBotHistory(storage(raw))
  assert.equal(migrated.current, 'two')
  assert.equal(migrated.bots.length,0)
  assert.ok(migrated.chats.every(c => c.botId === ''))
  assert.equal(migrated.chats[0].draft,'черновик')
  const persisted = JSON.stringify({bots:[],chats:[],current:''})
  assert.deepEqual(readBotHistory(storage(raw,persisted)).bots, [])
})
test('broken storage cannot be silently replaced and orphaned chats cannot load', () => {
  assert.throws(() => readBotHistory(storage(null,'{')))
  assert.throws(() => readBotHistory(storage(null,JSON.stringify({bots:[],chats:[chat('one')]}))))
  assert.equal(readBotHistory(storage(null,JSON.stringify({bots:[],chats:[{...chat('ordinary'),botId:''}]}))).chats[0].botId,'')
  assert.throws(() => botFields({name:' ',title:'Test',description:'Work'}))
})
test('existing bot history stays readable before a primary folder is selected', () => {
  const bot = {id:'old', name:'Old', title:'Title', description:'Fixture', memoryEnabled:false}
  const oldChat = {...chat('existing'), botId:bot.id, messages:[{role:'user',content:'saved'}]}
  const raw = JSON.stringify({bots:[bot], chats:[oldChat], current:oldChat.id})
  const history = readBotHistory(storage(null,raw))
  assert.deepEqual(history.chats,[oldChat])
  assert.equal(history.current,oldChat.id)
  assert.equal(history.bots[0].primaryFolder,undefined)
})
