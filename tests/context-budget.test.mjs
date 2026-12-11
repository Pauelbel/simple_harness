import assert from 'node:assert/strict'
import { test } from 'node:test'
import { budgetFor, prepareContext as prepare, inputUnits } from '../apps/src/lib/context-budget.ts'
import {planBatch} from '../scripts/context-dev.mjs'
const prepareContext = opts => prepare({...opts,plan:planBatch})

const history = Array.from({length:48}, (_,i)=>({role:i%2?'assistant':'user',content:'turn-'+i+' '+ 'a'.repeat(90)}))
const budget = budgetFor(4096,3072)
test('known provider window caps requested window; mandatory data is never trimmed', async () => {
  assert.equal(budget.window, 3072)
  assert.equal(budget.reserve, 384)
  assert.equal(budget.maximum, 2592)
  assert.equal(budgetFor(4096,2048,{trigger:2048,target:1024}).trigger,1024)
  assert.throws(()=>budgetFor(4096,undefined,{target:4000}),/диапазона/)
  await assert.rejects(prepareContext({history:[], prompt:'a'.repeat(4000), instructions:'system', budget, summarize:async()=>''}), /не помеща/)
})
test('compaction is cumulative, keeps turns intact, fits the actual input, and keeps originals', async () => {
  const snapshot = structuredClone(history)
  const calls = []
  const summarize = async messages => { calls.push(messages.at(-1).content); return 'Резюме '+calls.length }
  const opts={history,instructions:'системный текст',prompt:'новый запрос',budget,summarize}
  const a=await prepareContext(opts)
  assert.ok(a.summary.covered > 0 && a.summary.covered%2===0)
  assert.ok(inputUnits(a.messages)<=budget.maximum)
  assert.doesNotMatch(JSON.stringify(a.messages), /turn-0 /)
  assert.match(JSON.stringify(a.messages), /turn-47 /)
  const old=a.summary
  const b=await prepareContext({...opts,history:[...history,...history],summary:old})
  assert.ok(b.summary.covered>old.covered)
  assert.ok(calls.some(x=>x.includes(old.text)))
  assert.deepEqual(history,snapshot)
})
test('failed second batch leaves prior checkpoint and original history intact', async () => {
  const old={covered:2,text:'Старое резюме'}
  let calls=0
  await assert.rejects(prepareContext({history,summary:old,instructions:'system',prompt:'new',budget,
    summarize:async()=>{if(++calls===2) throw Error('модель недоступна'); return 'x'} }), /модель недоступна/)
  assert.deepEqual(old,{covered:2,text:'Старое резюме'})
  assert.equal(history.length,48)
})
