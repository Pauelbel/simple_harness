// Extracts facts after a completed turn and rejects stale results after edits or toggles.
import { SvelteMap } from 'svelte/reactivity'
import { directive, secret } from '../../../plugins/memory/memory'
import type { Bot } from './bot-history'
import { localBotMemory, applyFacts, relevantIds, selectMemory, type MemoryDoc, type MemoryEntry, type MemoryProvider } from './bot-memory-store'
import { directName, requestedNote } from './memory-facts'
import { eligibleMessage, extractionInput, maxMemoryText, memoryTemperature, resolveExtraction } from './bot-memory-extraction'
import { budgetFor } from './context-budget'
import { checkMemoryModel } from './memory-model-check'
import { modelId } from './model-library.svelte'
import { reply, type Message, type Profile } from './model'

export function createBotMemory(provider:MemoryProvider=localBotMemory(localStorage)) {
  const docs = new SvelteMap<string,MemoryDoc>()
  const errors = new SvelteMap<string,string>()
  const modelChecks = new SvelteMap<string,string>()
  const checking = new Set<string>()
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
  async function snapshot(bot:Bot,profile:Profile,prompt:string,history:readonly Message[],budget:ReturnType<typeof budgetFor>,signal:AbortSignal,isEnabled:()=>boolean) {
    if (!bot.memoryEnabled || budget.memoryLimit<=0 || signal.aborted) return ''
    const pending=queues.get(bot.id)
    if (pending) {
      let stop!:()=>void
      const cancelled=new Promise<void>(resolve=>{stop=resolve;signal.addEventListener('abort',stop,{once:true})})
      try { await Promise.race([pending,cancelled]) }
      finally { signal.removeEventListener('abort',stop) }
    }
    if (!isEnabled() || signal.aborted) return ''
    try {
      const doc = current(bot)
      if (!doc) return ''
      const visible={...doc,entries:doc.entries.filter(e=>!secret.test(e.text)&&!directive.test(e.text))}
      const version=revision(bot.id)
      let chosen:Set<string>|undefined
      if (visible.entries.some(e=>e.target==='memory')) {
        try {
          chosen=await relevantIds(visible,prompt,history,budget.maximum,async messages=>(await reply(profile,messages,{
            runId:crypto.randomUUID(),onUpdate:()=>{},temperature:memoryTemperature,maxTokens:Math.min(1536,budget.reserve),
            signal:AbortSignal.any([signal,AbortSignal.timeout(20000)]),
          })).content)
        } catch { /* Use local relevance ranking when the model is unavailable. */ }
      }
      if (!isEnabled() || version!==revision(bot.id) || signal.aborted) return ''
      return selectMemory(visible,prompt,budget.memoryLimit,chosen)
    } catch (e) { errors.set(bot.id,String(e)); return '' }
  }
  function change(bot:Bot,id:string,value?:string) {
    const doc = current(bot)
    if (!doc || !doc.entries.some(e=>e.id===id)) throw Error('Запись недоступна.')
    const text = value
    if (value !== undefined && (!text?.trim() || text.length>maxMemoryText || secret.test(text) || directive.test(text))) {
      throw Error('Введите текст без секретов длиной до 12 000 символов.')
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
    if (!bot.memoryEnabled || !eligibleMessage(prompt)) return
    const id=bot.id, version=revision(id)
    const live=()=>isEnabled() && revision(id)===version
    const task=(queues.get(id) ?? Promise.resolve()).then(async()=>{
      if (!live()) return
      const doc=current(bot)
      if (!doc || doc.seen.includes(source.turn)) return
      const user=doc.entries.filter(e=>e.target==='user').map(e=>e.text).slice(-20)
      const direct=directName(prompt)
      let facts
      if (direct) facts=[{target:'user' as const,text:direct,previous:user.find(x=>/^Меня зовут /iu.test(x))??''}]
      else {
        const budget=budgetFor(window)
        const maxTokens=Math.min(3072,budget.reserve)
        const {input,messages}=extractionInput(prompt,history,doc.entries,budget.maximum)
        const {content}=await reply(profile,messages,{onUpdate:()=>{},runId:crypto.randomUUID(),temperature:memoryTemperature,maxTokens,signal:AbortSignal.timeout(90000)})
        facts=resolveExtraction(content,input,doc.entries)
        // Keep verbatim, explicitly labelled standalone notes when the classifier abstains.
        const note=/^(?:запомни(?:те)?|remember)\s*:\s*/iu.test(prompt.trim()) ? requestedNote(prompt) : undefined
        if (!facts.length && note && /\S\s+[—=]\s+\S/u.test(note)) facts.push({target:'memory',text:note,previous:''})
        if (!facts.length && /^(?:пожалуйста[,\s]+|please\s+)?(?:запомни(?:те)?|remember)(?:[\s,:.!]|$)/iu.test(prompt.trim())) {
          throw Error('Уточните, какой факт запомнить, например «Запомни: наш редактор — Vim».')
        }
      }
      if (!live()) return
      const next=applyFacts(doc,facts,source)
      const model=modelId(profile)
      next.lastModel=model
      provider.write(id,next)
      docs.set(id,next)
      errors.delete(id)
      if (doc.lastModel && doc.lastModel!==model && !checking.has(model) && !modelChecks.has(model)) {
        checking.add(model)
        const budget=budgetFor(window)
        const ask=async(messages:Message[])=>(await reply(profile,messages,{onUpdate:()=>{},runId:crypto.randomUUID(),
          temperature:memoryTemperature,maxTokens:Math.min(3072,budget.reserve),signal:AbortSignal.timeout(90000)})).content
        void checkMemoryModel(ask,budget.maximum).then(()=>modelChecks.set(model,'')).catch(e=>{
          modelChecks.set(model,'Проверка памяти модели: '+String(e))
        }).finally(()=>checking.delete(model))
      }
    }).catch(e=>{ if(live()) errors.set(id,'Не удалось обновить память. '+String(e)) })
    queues.set(id,task)
    void task.then(()=>{if(queues.get(id)===task) queues.delete(id)})
  }
  return { invalidate, load, snapshot, change, observe,
    entries:(bot?:Bot)=>bot?.memoryEnabled ? docs.get(bot.id)?.entries ?? [] : [],
    error:(bot?:Bot)=>bot?.memoryEnabled ? errors.get(bot.id) || modelChecks.get(docs.get(bot.id)?.lastModel ?? '') : undefined }
}
export type BotMemory = ReturnType<typeof createBotMemory>
