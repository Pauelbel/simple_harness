import assert from 'node:assert/strict'
import {test} from 'node:test'
import {extractionInput, resolveExtraction} from '../apps/src/lib/bot-memory-extraction.ts'
import {checkMemoryModel} from '../apps/src/lib/memory-model-check.ts'

test('keeps approved blocks verbatim and rejects assistant, secret, ambiguous and unsupported sources',()=>{
  const block='Цель\n  1. Шаг\n  2. Результат'
  const history=[{role:'user',content:'Мой пароль: sample-secret'},
    {role:'user',content:'Вот образец\n'+block+'\nКонец образца'},{role:'assistant',content:'Другая форма'}]
  const {input}=extractionInput('Сохрани этот образец для будущих задач',history,[],8000)
  const resolve=item=>resolveExtraction(JSON.stringify({copies:[{source:1,evidence:'для будущих задач',...item}]}),input,[])
  assert.equal(input.context[0].content,'')
  assert.equal(resolve({start:'Цель',end:'Результат'})[0].text,block)
  assert.deepEqual(resolve({source:2}),[])
  assert.deepEqual(resolve({source:8}),[])
  assert.deepEqual(resolve({end:'нет такого текста'}),[])
  assert.deepEqual(resolve({replaces:'other-bot-id'}),[])
  assert.throws(()=>resolveExtraction('{"clarify":true}',input,[]),/Уточните/)
})

test('runtime model evaluation reports an empty or unreliable classifier',async()=>{
  await assert.rejects(checkMemoryModel(async()=>'{}',8000),/перенос шаблона/)
})

test('an exact current span grounds an edit even if the model omits its redundant evidence field',()=>{
  const old={id:'note',target:'memory',text:'Цель\nРезультат',changedAt:1}
  const {input}=extractionInput('Теперь в форме только поле «Итог».',[],[old],8000)
  const copy={source:'current',start:'Итог',end:'Итог',replaces:old.id}
  const run=item=>resolveExtraction(JSON.stringify({copies:[item]}),input,[old])
  assert.deepEqual(run(copy),[{text:'Итог',target:'memory',previous:old.text,verbatim:true}])
  assert.deepEqual(run({...copy,evidence:'invented'}),[])
  assert.deepEqual(run({...copy,start:'invented'}),[])
  assert.deepEqual(run({saved:'note',replaces:'note'}),[])
})

test('consolidates agreed sections across turns and keeps pending proposals out',()=>{
  const old={id:'report',target:'memory',text:'Шаги\nСреда',changedAt:1}
  const history=[{role:'assistant',content:'Предлагаю поле «Ожидаемый результат».'},
    {role:'user',content:'Да, включаем его.'},{role:'assistant',content:'Может быть, добавить цену?'}]
  const {input}=extractionInput('Тогда ставим ожидаемый результат первым.',history,[old],8000)
  const copy={evidence:'ставим ожидаемый результат первым',replaces:'report',parts:[
    {source:0,start:'Ожидаемый результат',end:'Ожидаемый результат',approvedBy:1},{saved:'report'}]}
  const run=item=>resolveExtraction(JSON.stringify({copies:[item]}),input,[old])
  assert.equal(run(copy)[0].text,'Ожидаемый результат\nШаги\nСреда')
  assert.deepEqual(run({...copy,parts:[{source:2,approvedBy:1},{saved:'report'}]}),[])
  assert.deepEqual(run({...copy,parts:[{saved:'missing'}, {saved:'report'}]}),[])
})
