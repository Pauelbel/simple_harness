import { invoke } from '@tauri-apps/api/core'
import type { Profile } from './model-server'

type Entry = {id:string; text:string; chat:string; origin?:string}
type Matches = {entries:Entry[]; semantic:boolean}
export function searchManualMemory(binding:{botId:string;chatId:string},query:string,profile?:Profile):Promise<Matches> {
  if(profile && !profile.compatible && query.trim()) {
    return invoke('chat_search_bot_memory',{binding,query,provider:{server:profile.server,model:profile.model}})
  }
  return invoke<Entry[]>('chat_manual_bot_memory',{binding,operation:{kind:'search',query}})
    .then(entries=>({entries,semantic:false}))
}
