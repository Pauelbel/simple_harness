// The provider stores independent bot documents and validates writes before replacing them.
export type MemoryEntry = {
  id:string; text:string; target:'user'|'memory'; changedAt:number
  source?:{ chat:string; turn:string }
}
export type MemoryDoc = { entries:MemoryEntry[]; seen:string[] }
export type MemoryProvider = { read:(bot:string)=>MemoryDoc; write:(bot:string,value:MemoryDoc)=>void }
const prefix = 'simple-harness.bot-memory.v1.'
export function localBotMemory(storage:Pick<Storage,'getItem'|'setItem'>):MemoryProvider {
  return {
    read(bot) {
      const raw=storage.getItem(prefix+bot)
      if (raw===null) return {entries:[],seen:[]}
      const value=JSON.parse(raw)
      if (!Array.isArray(value.entries) || !Array.isArray(value.seen) || value.seen.some((id:unknown)=>typeof id!=='string') ||
          value.entries.some((e:MemoryEntry)=>!e || typeof e.id!=='string' || typeof e.text!=='string' ||
            !['user','memory'].includes(e.target) || !Number.isFinite(e.changedAt) || (e.source &&
            (typeof e.source.chat!=='string' || typeof e.source.turn!=='string')))) throw Error('Не удалось прочитать память бота.')
      return value
    },
    write(bot,value) { storage.setItem(prefix+bot,JSON.stringify(value)) },
  }
}
const normalize = (s:string) => s.normalize('NFC').trim().toLowerCase().replace(/\s+/gu,' ')
export function applyFacts(doc:MemoryDoc, facts:{text:string;target:MemoryEntry['target'];previous:string}[],
                           source:NonNullable<MemoryEntry['source']>):MemoryDoc {
  if(doc.seen.includes(source.turn)) return doc
  const entries = doc.entries.slice()
  for (const fact of facts) {
    const index = entries.findIndex(entry => entry.target===fact.target && entry.text===fact.previous)
    if (fact.previous && index===-1) continue
    const old = entries[index]
    const text = fact.text.trim()
    if (!text) { if (index>=0) entries.splice(index,1); continue }
    if (entries.some((e,i) => i!==index && normalize(e.text)===normalize(text))) continue
    const item = {id:old?.id ?? crypto.randomUUID(), text, target:fact.target, changedAt:Date.now(), source}
    if (old) entries[index]=item
    else if (entries.length<256) entries.push(item)
  }
  return {entries,seen:[...doc.seen,source.turn]}
}
export function selectMemory(doc:MemoryDoc, query:string, units:number) {
  const tokens=new Set(query.toLowerCase().match(/[\p{L}\p{N}]{3,}/gu) ?? [])
  const score=(entry:MemoryEntry)=>(entry.text.toLowerCase().match(/[\p{L}\p{N}]{3,}/gu) ?? [])
    .filter(word=>tokens.has(word)).length
  const sorted=doc.entries.map(e=>({e,score:score(e)})).sort((a,b)=>b.score-a.score || b.e.changedAt-a.e.changedAt)
  const encoder=new TextEncoder()
  const pieces:string[]=[]
  for(const {e} of sorted) {
    const line='• '+e.text
    const size=encoder.encode(line).length+1
    if (size>units) continue
    units-=size
    pieces.push(line)
  }
  return pieces.join('\n')
}