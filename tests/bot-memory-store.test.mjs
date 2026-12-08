import assert from 'node:assert/strict'
import { test } from 'node:test'
import { applyFacts, localBotMemory, selectMemory } from '../apps/src/lib/bot-memory-store.ts'
test('stores per bot, preserves source and does not replay a deleted source', ()=>{
  const storage=new Map()
  const repo=localBotMemory({getItem:id=>storage.get(id)??null,setItem:(id,v)=>storage.set(id,v)})
  const fact={text:'Основной редактор Neovim',target:'memory',previous:''}
  const source={chat:'chat-a',turn:'turn-1'}
  const doc=applyFacts(repo.read('A'),[fact],source)
  repo.write('A',doc)
  assert.equal(repo.read('B').entries.length,0)
  assert.deepEqual(repo.read('A').entries[0].source,source)
  assert.match(selectMemory(doc,'редактор',80),/Neovim/)
  assert.equal(selectMemory(doc,'редактор',8),'')
  assert.deepEqual(applyFacts({...doc,entries:[]},[fact],source).entries,[])
})