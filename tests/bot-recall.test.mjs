import assert from 'node:assert/strict'
import { test } from 'node:test'
import { recallChats } from '../apps/src/lib/bot-recall.ts'

test('recall ranks matching excerpts only from earlier chats of the enabled bot', () => {
  const bot = {id:'a', memoryEnabled:true}
  const chat = (id, botId, content) => ({id, botId, messages:[{role:'user', content}]})
  const chats = [chat('here','a','Смета частная'),chat('old','a','Смета проекта 42'),
    chat('other','b','Смета проекта 99'),chat('ordinary','','Смета проекта 88')]
  assert.deepEqual(recallChats(bot, 'here', chats, 'смета проекта'), ['Смета проекта 42'])
  assert.deepEqual(recallChats({...bot,memoryEnabled:false}, 'here', chats, 'смета'), [])
  assert.deepEqual(recallChats(bot, 'here', chats, 'договор'), [])
  assert.deepEqual(recallChats(bot,'here',chats,'смета проекта',true),['Смета проекта 42'])
  assert.deepEqual(recallChats(bot,'here',chats,'смета',true),[])
})
