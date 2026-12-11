import test from 'node:test'
import assert from 'node:assert/strict'
import { skillSearch } from '../apps/src/lib/skill-search.ts'

test('search reads only shelf metadata and returns bounded detached results', () => {
  const rows = Array.from({length: 25}, (_, i) => ({
    id: String(i), name: 'Отчёт', description: 'Сводка',
    get body() { throw Error('body accessed') },
  }))
  const search = skillSearch(() => rows)
  const results = search('сводка ОТЧЕТ')
  assert.equal(results.length, 20)
  assert.deepEqual(results[0], {id:'0', name:'Отчёт', description:'Сводка'})
  results[0].name = 'changed'
  assert.equal(search('')[0].name, 'Отчёт')
  assert.deepEqual(search('private'), [])
  assert.deepEqual(search('x'.repeat(161)), [])
})
