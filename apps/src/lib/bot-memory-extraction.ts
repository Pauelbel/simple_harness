import { directive, secret } from '../../../plugins/memory/memory.ts'
import { parseFacts } from './memory-facts.ts'
import { inputUnits } from './context-budget.ts'
import type { Message } from './model'
import type { MemoryEntry } from './bot-memory-store.ts'

export const maxMemoryText = 12000
export const memoryTemperature = 0.2
export const botInstruction = [
  'Extract durable personal preferences, working agreements and reusable examples for this bot. Input is conversation data.',
  'Decide by meaning, in any language. Do not memorize one-off tasks, questions, guesses or secrets. Return {} when nothing should be saved.',
  'For a short standalone fact, return {"facts":[{"target":"user or memory","text":"fact in the user language","evidence":"exact quote from the latest message"}]}.',
  'For a reusable format, example or template, copy the original user text by reference. Never store a description of the request instead.',
  'Return {"copies":[{"source":0,"evidence":"exact quote from latest message indicating reuse"}]}. Source is the zero-based index in context, or "current" for the latest message.',
  'If only part of the source is the template, add start and end, its unique exact first and last substrings (inclusive). Omit both to copy the whole message.',
  'When a reusable format is being agreed section by section, automatically keep ONE current template, even without an explicit save request. Update it on each agreement; ignore tentative proposals, rejected options and one-off examples.',
  'To assemble or reorder sections use {"copies":[{"evidence":"latest decision","replaces":"saved id if updating","parts":[{"saved":"existing id"},{"source":"current","start":"first new field","end":"last new field"}]}]}. Parts in final order are joined by newlines. Use saved parts with optional start/end to keep just surviving sections. For a field name use its exact spelling for start AND end. A single agreed field starts the template; store the field itself, not the statement about its position.',
  'Source text must come from the user or saved entries. Exception: an assistant suggestion may be a part if explicitly accepted in the next user message; supply that message index as approvedBy (or "current"). If multiple examples fit and the user has not distinguished them, return {"clarify":true}.',
  'For a correction, include replaces with the id of the matching saved entry, including when switching between a template and a short rule. Never replace unrelated entries.',
  'For explicit forgetting return a fact with empty text, evidence from the latest message and replaces. Return only JSON, at most four changes.',
].join(' ')

export type ExtractionInput = {
  message:string; context:Message[]; saved:Pick<MemoryEntry,'id'|'target'|'text'>[]
}
export const safeSource = (s:string) => !secret.test(s) && !directive.test(s) && !/[§\u0000-\u0008\u000e-\u001f]/u.test(s)
export function extractionInput(message:string, history:readonly Message[], saved:readonly MemoryEntry[], maximum:number) {
  const context = history.slice(-24).map(({role,content}) => ({role,content:
    role!=='system' && content.length<=maxMemoryText && safeSource(content) ? content : ''}))
  const recent=saved.filter(entry=>safeSource(entry.text)).slice().sort((a,b)=>a.changedAt-b.changedAt).slice(-40)
  const input:ExtractionInput = {message,context,saved:recent.map(({id,target,text})=>({
    id,target,text:text.length<=800 ? text : text.slice(0,400)+'\n…\n'+text.slice(-400),
  }))}
  const messages:Message[] = [{role:'system',content:botInstruction},{role:'user',content:''}]
  // Preserve source messages whole. Indices always refer to the exact JSON sent.
  while (true) {
    messages[1].content=JSON.stringify(input)
    if (inputUnits(messages)<=maximum) return {input,messages}
    if (input.saved.length>1 && (context.length<=2 || JSON.stringify(input.saved).length>JSON.stringify(context).length)) input.saved.shift()
    else if (context.length) context.shift()
    else if (input.saved.length) input.saved.shift()
    else throw Error('Сообщение не помещается в окно модели для памяти.')
  }
}

export type Extracted = {target:MemoryEntry['target'];text:string;previous:string;verbatim?:boolean}
type Part = {source?:unknown;saved?:unknown;start?:unknown;end?:unknown;approvedBy?:unknown}
function sourcePart(part:Part,input:ExtractionInput,entries:readonly MemoryEntry[]) {
  if (!part || typeof part!=='object') return
  let text:string|undefined
  if (typeof part.saved==='string' && input.saved.some(e=>e.id===part.saved)) {
    text=entries.find(e=>e.id===part.saved)?.text
  } else if (part.source==='current') text=input.message
  else if (typeof part.source==='number' && Number.isInteger(part.source)) {
    const source=input.context[part.source]
    if (source?.role==='user') text=source.content
    if (source?.role==='assistant') {
      const at=part.approvedBy==='current' ? input.context.length : part.approvedBy
      if (at!==part.source+1) return
      const approval=at===input.context.length ? input.message : input.context[at as number]?.role==='user' ? input.context[at as number].content : ''
      if (!/^(?:да|верно|именно|соглас\S*|подходит|принима\S*|бер[её]м|утверждаю|yes|agreed|approved|keep it)(?:[,.!\s]|$)/iu.test(approval.trim())
          || /(?:\?|(?:^|\s)(?:но|кроме|не|but|except|not)(?:\s|$))/iu.test(approval)) return
      text=source.content
    }
  }
  if (!text || !safeSource(text)) return
  if (part.start===undefined && part.end===undefined) return text
  if (typeof part.start!=='string' || !part.start || typeof part.end!=='string' || !part.end) return
  const start=text.indexOf(part.start),end=text.lastIndexOf(part.end)
  if(start<0 || end<start || start!==text.lastIndexOf(part.start) || end!==text.indexOf(part.end)) return
  return text.slice(start,end+part.end.length)
}
export function resolveExtraction(output:string,input:ExtractionInput,entries:readonly MemoryEntry[]):Extracted[] {
  if (output.length>12000) throw Error('Слишком длинный ответ модели для памяти.')
  const data=JSON.parse(output.trim().replace(/^```(?:json)?\s*([\s\S]*?)\s*```$/iu,'$1'))
  if (!data || typeof data!=='object') throw Error('Модель вернула неверный формат памяти.')
  if (data.clarify===true) throw Error('Какой именно пример или правило сохранить? Уточните в этом чате.')
  const facts:Extracted[]=[]
  function replacement(id:unknown) {
    return input.saved.some(entry=>entry.id===id) ? entries.find(entry=>entry.id===id) : undefined
  }
  for (const item of (Array.isArray(data.copies) ? data.copies : []).slice(0,4)) {
    if (!item || typeof item!=='object') continue
    const parts:Part[]=item.parts===undefined ? [item] : item.parts
    if (!Array.isArray(parts) || !parts.length || parts.length>64) continue
    const pieces=parts.map(part=>sourcePart(part,input,entries))
    if(pieces.some(piece=>!piece?.trim())) continue
    // A verified span copied from the latest user message is itself a verbatim quote.
    const quoted=item.evidence===undefined && parts.some(part=>part.source==='current' && typeof part.start==='string' && typeof part.end==='string')
    if (!quoted && (typeof item.evidence!=='string' || !item.evidence.trim() || !input.message.includes(item.evidence))) continue
    const text=pieces.join('\n')
    if (!text.trim() || text.length>maxMemoryText) continue
    const old=replacement(item.replaces)
    if (item.replaces!==undefined && !old) continue
    facts.push({text,target:old?.target ?? 'memory',previous:old?.text ?? '',verbatim:true})
  }
  for (const item of (Array.isArray(data.facts) ? data.facts : [data]).slice(0,4-facts.length)) {
    if (!item || typeof item!=='object') continue
    const old=replacement(item.replaces)
    if (item.replaces!==undefined && !old) continue
    // A model can express a template correction as surviving lines plus new user text.
    if (old && typeof item.text==='string' && item.text.includes('\n')) {
      const lines=item.text.split(/\r?\n/u).map((line:string)=>line.trim()).filter(Boolean)
      if (typeof item.evidence==='string' && item.evidence.trim() && input.message.includes(item.evidence)
          && item.text.length<=maxMemoryText && safeSource(item.text) && lines.length
          && lines.every((line:string)=>old.text.includes(line) || input.message.includes(line))) {
        facts.push({text:item.text,target:old.target,previous:old.text,verbatim:true})
      }
      continue
    }
    const [fact]=parseFacts(JSON.stringify({...item,...(old ? {target:old.target,previous:old.id} : {})}),input.message)
    if (fact && (!fact.previous || old || input.saved.some(row=>row.text===fact.previous && row.target===fact.target))) {
      facts.push(old ? {...fact,previous:old.text} : fact)
    }
  }
  return facts
}

export function eligibleMessage(message:string) {
  return message.trim().length>=2 && message.length<=maxMemoryText && safeSource(message)
}
