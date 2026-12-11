import { safeSource } from './bot-memory-extraction.ts'

type PastChat = { id:string; botId:string; messages:readonly {role:string; content:string}[] }

const stopWords = new Set(['этого','этот','этом','когда','который','можно','нужно','сделай','пожалуйста','чтобы','также','please','with','that','this','make','what','have'])

export function recallChats(bot:{id:string; memoryEnabled:boolean}, current:string, chats:readonly PastChat[], query:string, automatic=false) {
  if (!bot.id || !bot.memoryEnabled) return []
  const normalize = (text:string) => text.toLowerCase().replaceAll('ё','е')
  const terms = [...new Set(normalize(query).match(/[\p{L}\p{N}]+/gu))]
    .filter(term=>!automatic || (term.length>=4 && !stopWords.has(term))).slice(0,16)
  const minimum = automatic ? 2 : 1
  if (terms.length < minimum) return []
  const hits:{score:number; excerpt:string}[] = []
  for (const chat of chats) {
    if (chat.botId !== bot.id || chat.id === current) continue
    for (const row of chat.messages.slice().reverse()) {
      if (!safeSource(row.content) || row.content.startsWith('/вспомни')) continue
      const text = normalize(row.content)
      const matched = terms.filter(term => text.includes(term))
      if (matched.length < minimum) continue
      const start = Math.max(0, text.indexOf(matched[0]) - 100)
      const excerpt = (start ? '…' : '') + row.content.slice(start,start+480) + (row.content.length>start+480 ? '…' : '')
      if (hits.some(hit=>hit.excerpt===excerpt)) continue
      hits.push({score:matched.length,excerpt})
      hits.sort((a,b)=>b.score-a.score)
      if (hits.length>4) hits.pop()
    }
  }
  return hits.map(hit=>hit.excerpt)
}
