import { extractionInput, resolveExtraction } from './bot-memory-extraction.ts'
import { applyFacts, relevantIds, selectMemory, type MemoryDoc } from './bot-memory-store.ts'
import type { Message } from './model'

// Replay a synthetic dialogue against a newly selected model, entirely outside user storage.
export async function checkMemoryModel(ask:(messages:Message[])=>Promise<string>,maximum:number) {
  const template='Форма заметки\nЦель\nРезультат'
  let doc:MemoryDoc={entries:[],seen:[]}
  async function turn(message:string,history:Message[]=[]) {
    const {input,messages}=extractionInput(message,history,doc.entries,maximum)
    const facts=resolveExtraction(await ask(messages),input,doc.entries)
    doc=applyFacts(doc,facts,{chat:'sample',turn:message})
  }
  await turn('Для будущих заметок используй форму из моего сообщения.',[{role:'user',content:template}])
  const freshQuery='Оформи рабочую заметку по нашей договорённости.'
  const selected=await relevantIds(doc,freshQuery,[],maximum,ask)
  if (!selected || !selectMemory(doc,freshQuery,2048,selected).includes(template)) throw Error('перенос шаблона в новый чат')
  await turn('Замени прежнюю форму заметки. Теперь в ней только поле «Итог».')
  if (doc.entries.length!==1 || !doc.entries[0].text.includes('Итог') || doc.entries[0].text.includes('Результат')) throw Error('обновление правила')
  const current=doc.entries[0].text
  await turn('Только для этого сообщения посчитай сумму 17 и 25.')
  if (doc.entries.length!==1 || doc.entries[0].text!==current) throw Error('исключение разовой просьбы')
  doc={entries:[],seen:[]}
  const first='В нашем шаблоне отчёта первым всегда идёт поле «Среда».'
  await turn(first)
  await turn('После него у нас идёт поле «Шаги».',[
    {role:'user',content:first},{role:'assistant',content:'Первое поле — «Среда».'},
  ])
  const assembled=doc.entries[0]?.text ?? ''
  if(doc.entries.length!==1 || !/среда[\s\S]*шаги/iu.test(assembled)) throw Error('сборка согласованных пунктов')
}
