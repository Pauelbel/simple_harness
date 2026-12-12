import './app.css'
import './workspace.css'
import './screens/chat.css'
import './dropdowns.css'
import { mount } from 'svelte'
import App from './App.svelte'

import {botHistoryKey,readBotHistory} from './lib/bot-history'
import {loadRevisions,reconcileRevisions,markPromptRecoveryFailed} from './lib/prompt-revisions'

async function start(){
  try{
    const saved=readBotHistory(localStorage)
    if(saved.bots.some(bot=>bot.registeredChatId) && reconcileRevisions(saved.bots,await loadRevisions())){
      localStorage.setItem(botHistoryKey,JSON.stringify(saved))
    }
  }catch{
    // Chat stays read-only if its saved instructions cannot be recovered.
    markPromptRecoveryFailed()
  }
  mount(App, {target:document.getElementById('app')!})
}
void start()
