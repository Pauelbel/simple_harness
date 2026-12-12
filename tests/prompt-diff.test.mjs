import assert from 'node:assert/strict'
import test from 'node:test'
import {promptDiff} from '../apps/src/lib/prompt-diff.ts'

test('proposal review preserves both exact texts around the changed words',()=>{
  for(const [before,after] of [['Сохрани черновик.','Сохрани отчёт.'],['','Добавить'],['Удалить',''],['А А','А'],['Да','Да'],['a\nb','a  b'],['👩‍💻!','👩‍💻?']]){
    const {prefix,removed,added,suffix}=promptDiff(before,after)
    assert.equal(prefix+removed+suffix,before)
    assert.equal(prefix+added+suffix,after)
  }
  assert.deepEqual(promptDiff('Сохрани черновик.','Сохрани отчёт.'),{prefix:'Сохрани ',removed:'черновик',added:'отчёт',suffix:'.'})
})
