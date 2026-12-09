// Extracts facts after a completed turn and rejects stale results after edits or toggles.
import { SvelteMap } from 'svelte/reactivity'
import { directive, secret } from '../../../plugins/memory/memory'
import type { Bot } from './bot-history'
import { localBotMemory, applyFacts, selectMemory, type MemoryDoc, type MemoryEntry, type MemoryProvider } from './bot-memory-store'
import { canLearn, directName, instruction, parseFacts, recentContext, requestedNote } from './memory-facts'
import { budgetFor, inputUnits } from './context-budget'
import { reply, type Message, type Profile } from './model'

export function createBotMemory(provider:MemoryProvider=localBotMemory(localStorage)) {
  const docs = new SvelteMap<string,MemoryDoc>()
  const errors = new SvelteMap<string,string>()
  const revisions = new Map<string,number>()
  const queues = new Map<string,Promise<void>>()
  const revision = (id:string) => revisions.get(id) ?? 0
  function invalidate(id:string) { revisions.set(id,revision(id)+1); docs.delete(id); errors.delete(id) }
  function load(bot:Bot) {
    if (!bot.memoryEnabled) return
    try { if (!docs.has(bot.id)) docs.set(bot.id,provider.read(bot.id)) }
    catch (e) { errors.set(bot.id,String(e)) }
  }
  function current(bot:Bot) {
    if (!bot.memoryEnabled) return
    return docs.get(bot.id) ?? provider.read(bot.id)
  }
  function snapshot(bot:Bot,prompt:string,limit:number) {
    try {
      const doc = current(bot)
      if (!doc) return ''
      return selectMemory({...doc,entries:doc.entries.filter(e=>!secret.test(e.text)&&!directive.test(e.text))},prompt,limit)
    } catch (e) { errors.set(bot.id,String(e)); return '' }
  }
  function change(bot:Bot,id:string,value?:string) {
    const doc = current(bot)
    if (!doc || !doc.entries.some(e=>e.id===id)) throw Error('Запись недоступна.')
    const text = value?.trim()
    if (value !== undefined && (!text || text.length>600 || secret.test(text) || directive.test(text))) {
      throw Error('Введите один безопасный факт длиной до 600 символов.')
    }
    const entries = text ? doc.entries.map(e=>e.id===id?{...e,text,changedAt:Date.now()}:e)
      : doc.entries.filter(e=>e.id!==id)
    const next={...doc,entries}
    provider.write(bot.id,next)
    revisions.set(bot.id,revision(bot.id)+1)
    docs.set(bot.id,next)
    errors.delete(bot.id)
  }
  function observe(bot:Bot, source:NonNullable<MemoryEntry['source']>, profile:Profile,prompt:string,
                   history:readonly Message[],window:number,isEnabled:()=>boolean) {
    if (!bot.memoryEnabled || !canLearn(prompt)) return
    const id=bot.id, version=revision(id)
    const live=()=>isEnabled() && revision(id)===version
    const task=(queues.get(id) ?? Promise.resolve()).then(async()=>{
      if (!live()) return
      const doc=current(bot)
      if (!doc || doc.seen.includes(source.turn)) return
      const user=doc.entries.filter(e=>e.target==='user').map(e=>e.text).slice(-20)
      const memory=doc.entries.filter(e=>e.target==='memory').map(e=>e.text).slice(-20)
      const direct=directName(prompt)
      const note=requestedNote(prompt)
      let facts
      if (direct) facts=[{target:'user' as const,text:direct,previous:user.find(x=>/^Меня зовут /iu.test(x))??''}]
      else if (note) facts=[{target:'memory' as const,text:note,previous:''}]
      else {
        const budget=budgetFor(window)
        const maxTokens=Math.min(1024,budget.reserve)
        const context=recentContext(history)
        const messages:Message[]=[{role:'system',content:instruction},{role:'user',content:''}]
        do {
          messages[1].content=JSON.stringify({message:prompt,context,user,memory})
          if (inputUnits(messages)<=budget.maximum) break
          if (context.length) context.splice(0,2)
          else if (memory.length) memory.shift()
          else if (user.length) user.shift()
          else return
        } while (true)
        const {content}=await reply(profile,messages,{onUpdate:()=>{},runId:crypto.randomUUID(),maxTokens})
        facts=parseFacts(content,prompt)
        if (!facts.length && /^(?:пожалуйста[,\s]+|please\s+)?(?:запомни(?:те)?|remember)(?:[\s,:.!]|$)/iu.test(prompt.trim())) {
          throw Error('Уточните, какой факт запомнить, например «Запомни: наш редактор — Vim».')
        }
      }
      if (!live()) return
      const next=applyFacts(doc,facts,source)
      provider.write(id,next)
      docs.set(id,next)
      errors.delete(id)
    }).catch(e=>{ if(live()) errors.set(id,'Не удалось обновить память. '+String(e)) })
    queues.set(id,task)
    void task.then(()=>{if(queues.get(id)===task) queues.delete(id)})
  }
  return { invalidate, load, snapshot, change, observe,
    entries:(bot?:Bot)=>bot?.memoryEnabled ? docs.get(bot.id)?.entries ?? [] : [],
    error:(bot?:Bot)=>bot?.memoryEnabled ? errors.get(bot.id) : undefined }
}
export type BotMemory = ReturnType<typeof createBotMemory>
