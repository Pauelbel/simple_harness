import assert from 'node:assert/strict'
import { test } from 'node:test'
import { historyKey, readHistory, projectName } from '../apps/src/lib/session-history.ts'

const legacy = 'simple-harness.dialogues.v2'
const chat = {id:'old', images:[{id:'image'}], draft:'Черновик', skill:'auto',
  messages:[{role:'user',content:'Вопрос'}, {role:'assistant',content:'Ответ'}]}
const store = data => ({getItem:key => data[key] ?? null})

test('imports profiles once as projects, preserving chats, drafts and attachments without permissions or cross-session facts', () => {
  const source = JSON.stringify({
    bots:[{id:'a',title:'Личное'}, {id:'b',title:'Архив',archived:true}],
    chats:[{...chat,botId:''}, {...chat,id:'two',botId:'a',memory:['private'],goal:'old',lastRun:{status:'running'}},
      {...chat,id:'hidden',botId:'b'}], current:'two',
  })
  const saved = readHistory(store({[legacy]:source}))
  assert.deepEqual(saved.projects.map(p => p.name), ['Личное','Личное (2)'])
  assert.equal(saved.current,'two')
  assert.deepEqual(saved.chats.map(c => c.id), ['old','two'])
  assert.deepEqual(saved.chats[0].messages,chat.messages)
  assert.deepEqual(saved.chats[1].images,chat.images)
  assert.equal(saved.chats[1].draft,chat.draft)
  assert.equal(saved.chats[1].lastRun.status,'interrupted')
  assert.equal(saved.chats[1].projectId,saved.projects[1].id)
  assert.doesNotMatch(JSON.stringify(saved), /private|botId|hidden|goal/)
  saved.chats.pop()
  saved.current='old'
  assert.equal(readHistory(store({[legacy]:source,[historyKey]:JSON.stringify(saved)})).chats.length,1)
})

test('bad current history never falls back to an older version or discards an unreadable session', () => {
  const good = JSON.stringify({chats:[chat],current:'old'})
  const data = {'simple-harness.dialogues.v1':good}
  assert.equal(readHistory(store(data)).chats[0].projectId,'personal')
  for (const broken of ['{',good,JSON.stringify({projects:[{id:'x',name:'X'}], chats:[chat]})]) {
    assert.throws(()=>readHistory(store({...data,[historyKey]:broken})))
  }
  assert.throws(()=>readHistory(store({[legacy]:JSON.stringify({bots:[],chats:[{...chat,botId:'missing'}]})})))
})

test('project names reject empty strings, duplicates and oversize labels', () => {
  const projects = [{name:'Тест',id:'one'}]
  for (const name of ['  ', ' тест ', 'a'.repeat(81)]) assert.throws(()=>projectName(name, projects))
  assert.equal(projectName(' Тест ', projects, 'one'), 'Тест')
})
