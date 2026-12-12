import { invoke } from '@tauri-apps/api/core'
import { budgetFor, estimate, inputUnits } from './context-budget.ts'
import { planBatch } from './context-planner.ts'
import type { Message, Profile } from './model'
import type { Bot } from './bot-history'

type Turn = Message & {turnId?:string}
type Revision = {id:number;anchor:string;text:string}

export async function registeredContext(bot:Bot,chatId:string,history:readonly Turn[],current:Message,system:string,profile:Profile,document?:string) {
  const budget=budgetFor(bot.contextWindow,bot.providerWindow,bot.tuning)
  const maximum=Math.min(5400,budget.maximum)
  const trigger=Math.min(4600,budget.trigger,maximum)
  const target=Math.min(3400,budget.target,trigger)
  const limit=Math.min(1536,budget.summaryLimit)
  const binding={botId:bot.id,chatId}
  const plain=(rows:readonly Message[])=>rows.map(({role,content})=>({role,content}))
  const excerpts=document?[{role:'user' as const,content:document}]:[]
  const envelope=(start:number,summary?:Revision)=>[
    ...(system?[{role:'system' as const,content:system}]:[]),
    ...(summary?[{role:'user' as const,content:JSON.stringify({chat_summary:summary.text})}]:[]),
    ...plain(history.slice(start)),...excerpts,{role:current.role,content:current.content},
  ]
  const fits=(start:number,bound:number,summary?:Revision)=>{
    const rows=envelope(start,summary)
    return rows.length<=34 && inputUnits(rows)<=bound && estimate(JSON.stringify(rows))<=5800
  }
  const result=(start:number,summary?:Revision)=>({messages:[...plain(history.slice(start)),...excerpts,{role:current.role,content:current.content}],summaryId:summary?.id})
  if(document && !fits(history.length,maximum))throw Error('Вопрос и цитаты превышают бюджет чата. Сократите вопрос или уберите документ.')
  if(fits(0,trigger) || !history.length)return result(0)
  if(profile.compatible)throw Error('Для сжатия выберите локальную модель.')
  const groups=history.flatMap((row,index)=>row.role==='user' && row.turnId?[{index,id:row.turnId}]:[])
  if(groups[0]?.index!==0)throw Error('Не удалось подтвердить границу истории. Черновик сохранён.')
  const latest=await invoke<Revision|null>('chat_registered_summary',{binding,operation:{action:'latest'}})
  const lastGroup=groups.findIndex(group=>group.id===latest?.anchor)
  const start=lastGroup<0?0:(groups[lastGroup+1]?.index ?? history.length)
  const prior=lastGroup<0?undefined:latest ?? undefined
  if(prior && fits(start,trigger,prior))return result(start,prior)
  const pending=groups.slice(lastGroup+1)
  if(!pending.length)throw Error('Запрос со сводкой не помещается в окно. Сократите ввод.')
  // The native summarizer accepts only an owned turn ID. The planner needs
  // original sizes to decide coverage, but no original text crosses this boundary.
  const sizes=pending.map((group,i)=>inputUnits(history.slice(group.index,pending[i+1]?.index ?? history.length))-32)
  const count=await planBatch({rows:[...sizes.map(n=>[true,n,0,0] as [boolean,number,number,number]),[true,0,0,0]],
    fixed:inputUnits(envelope(history.length))+limit,envelopeBytes:0,envelopeChars:0,maximum,target})
  let cover=Math.min(count,pending.length)
  while(cover<pending.length && !fits(pending[cover].index,Math.max(1,target-limit)))cover++
  if(!cover)throw Error('Не удалось выбрать законченный ход для сжатия.')
  const anchor=pending[cover-1].id
  try {
    const summary=await invoke<Revision>('chat_registered_summary',{binding,operation:{action:'create',anchor,model:profile.model,server:profile.server,limit}})
    const next=pending[cover]?.index ?? history.length
    if(summary.anchor!==anchor || !fits(next,maximum,summary))throw Error('Сводка не помещается в окно.')
    return result(next,summary)
  }catch(e){
    if(fits(start,maximum,prior))return result(start,prior)
    throw e
  }
}
