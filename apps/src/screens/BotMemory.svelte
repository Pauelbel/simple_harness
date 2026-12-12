<script lang="ts">
  import { untrack } from 'svelte'
  import { invoke } from '@tauri-apps/api/core'
  import { modelId, type ModelLibrary } from '../lib/model-library.svelte'
  import { searchManualMemory } from '../lib/manual-memory-search'
  import type { Bot } from '../lib/bot-history'
  import type { BotMemory } from '../lib/bot-memory.svelte'
  import type { MemoryEntry } from '../lib/bot-memory-store'
  import { maxMemoryText } from '../lib/bot-memory-extraction'
  let {bot, memory, toggle, openSource, chatId, library}:{
    library:ModelLibrary
    bot:Bot|undefined; chatId?:string; memory:BotMemory; toggle:(id:string, value:boolean)=>void; openSource:(id:string)=>void
  }=$props()
  type DisplayEntry = Pick<MemoryEntry,'id'|'text'> & {changedAt?:number; source?:{chat:string};origin?:string}
  type Route={server:string;model:string}
  let extraction=$state<Route|null>(null)
  let delivery=$state<Route|null>(null)
  let changingDelivery=$state(false)
  async function setDelivery(action:'read'|'enable'|'disable') {
    if(!bot?.registeredChatId)return
    changingDelivery=true
    try{
      const {server,model}=library.selected
      delivery=await invoke<Route|null>('chat_memory_delivery',{
        binding:{botId:bot.id,chatId:chatId ?? bot.registeredChatId},
        setting:action==='enable'?{action,route:{server,model}}:{action}
      })
    }finally{changingDelivery=false}
  }
  let configuring=$state(false)
  async function configure(action:'read'|'disable'|'enable',route?:Route){
    if(!bot?.registeredChatId)return
    configuring=true
    try{
      extraction=await invoke<Route|null>('chat_memory_extraction_settings',{
        binding:{botId:bot.id,chatId:chatId ?? bot.registeredChatId},
        setting:action==='enable'?{action,route}:{action}
      })
    }finally{configuring=false}
  }
  let editing=$state<DisplayEntry>()
  let text=$state('')
  let error=$state('')
  let dialog:HTMLDialogElement
  let manual=$state<DisplayEntry[]>([])
  let query=$state('')
  let searchStatus=$state('')
  let busy=$state(false)
  let request=0
  const registered=$derived(!!bot?.registeredChatId)
  const entries:DisplayEntry[]=$derived(registered ? manual : memory.entries(bot))
  function call(operation: Record<string,string>) {
    return invoke<{id:string;text:string;chat:string}[]>('chat_manual_bot_memory',{
      binding:{botId:bot?.id,chatId:chatId ?? bot?.registeredChatId},operation
    })
  }
  async function search() {
    const version=++request
    try {
      if(!bot?.registeredChatId) return
      const provider=library.embedding
      const result=await searchManualMemory({botId:bot.id,chatId:chatId ?? bot.registeredChatId},query,provider)
      if(version===request) {
        manual=result.entries.map(row=>({id:row.id,text:row.text,source:{chat:row.chat},origin:row.origin}))
        searchStatus=provider && query.trim() && !result.semantic ? 'Доступны результаты полнотекстового поиска.' : ''
        error=''
      }
    } catch(e) { if(version===request) { manual=[]; error=String(e) } }
  }
  $effect(()=>{
    const owner=bot
    if(owner?.memoryEnabled) untrack(()=>{
      if(owner.registeredChatId) { void search(); void configure('read').catch(e=>error=String(e)); void setDelivery('read').catch(e=>error=String(e)) }
      else memory.load(owner)
    })
  })
  async function update(value:boolean) {
    if (!bot) return
    try { if(!value && bot.registeredChatId) { await setDelivery('disable'); await configure('disable') } toggle(bot.id,value); error='' }
    catch (e) { error=String(e) }
  }
  function edit(entry?:DisplayEntry) {
    editing=entry
    text=entry?.text ?? ''
    error=''
    dialog.showModal()
  }
  async function save(remove=false) {
    if (!bot?.memoryEnabled || busy) return
    busy=true
    try {
      if(registered) {
        await call(editing ? (remove ? {kind:'delete',id:editing.id} : {kind:'edit',id:editing.id,text}) : {kind:'add',text})
        dialog.close()
        await search()
      } else if(editing) {
        memory.change(bot,editing.id,remove?undefined:text); dialog.close(); error=''
      }
    }
    catch (e) { error=String(e) }
    finally { busy=false }
  }
</script>

<section class="settings-content" aria-label="Долговременная память бота">
  {#if bot}
    <h2>Память: {bot.title}</h2>
    <label class="memory-toggle"><input type="checkbox" role="switch" checked={bot.memoryEnabled}
      onchange={e=>update(e.currentTarget.checked)} /> {registered ? 'Ручная память между чатами' : 'Запоминать между чатами'}</label>
    {#if error}<p role="alert">{error}</p>{/if}
    {#if bot.memoryEnabled}
      {#if registered}
        <label class="memory-toggle"><input type="checkbox" role="switch" aria-label="Передавать память в локальный чат" checked={!!delivery}
          disabled={changingDelivery || (!delivery && (!library.selected.model || !!library.selected.compatible))}
          onchange={async e=>{try{await setDelivery(e.currentTarget.checked?'enable':'disable');error=''}catch(reason){error=String(reason)}}}/>
          Передавать до трёх найденных записей в локальный чат
        </label>
        <p class="hint">{delivery ? `Разрешённая модель: ${delivery.model} · ${delivery.server}` : 'Для включения выберите локальную чат-модель.'}</p>
        <details>
          <summary>Автоизвлечение памяти этого бота</summary>
          <p class="hint">После завершения задачи и подтверждённого сохранения результата локальная модель проверяет короткое утверждение владельца. Например, «Правило: формат отчёта = Markdown».</p>
          <label>Модель извлечения
            <select class="control-field" disabled={configuring} value={extraction ? modelId(extraction) : ''} onchange={async e=>{
              const profile=library.embeddingChoices.find(p=>modelId(p)===e.currentTarget.value)
              try { await configure(profile?'enable':'disable',profile && {server:profile.server,model:profile.model});error='' }
              catch(reason){error=String(reason)}
            }}>
              <option value="">Выключено</option>
              {#each library.embeddingChoices as profile}
                <option value={modelId(profile)}>{profile.model} · {profile.server}</option>
              {/each}
              {#if extraction && !library.embeddingChoices.some(p=>modelId(p)===modelId(extraction!))}
                <option value={modelId(extraction)}>{extraction.model} · {extraction.server}</option>
              {/if}
            </select>
          </label>
        </details>
        <details>
          <summary>Модель семантического поиска</summary>
          <p class="hint">Настройка общая для ботов. При поиске и перед задачей выбранная локальная модель получает поисковый текст и записи памяти текущего бота для индексации.</p>
          <label>Локальная модель
            <select aria-label="Локальная модель поиска" class="control-field" value={library.embedding ? modelId(library.embedding) : ''} onchange={e=>{
              try { library.selectEmbedding(e.currentTarget.value); void search() } catch(reason) { error=String(reason) }
            }}>
              <option value="">Только полнотекстовый поиск</option>
              {#each library.embeddingChoices as profile}
                <option value={modelId(profile)}>{profile.model} · {profile.server}</option>
              {/each}
            </select>
          </label>
          <p class="hint">Добавьте модель с поддержкой embeddings в настройках моделей.</p>
        </details>
        <form onsubmit={e=>{e.preventDefault();void search()}}>
          <label>Поиск по записям<input class="control-field" bind:value={query} maxlength="1024" type="search" /></label>
          <button class="button">Найти</button>
          <button type="button" class="button" onclick={()=>edit()}>Добавить запись</button>
        </form>
        {#if searchStatus}<p role="status">{searchStatus}</p>{/if}
      {:else}
        <p class="hint">Бот сохраняет предпочтения, правила и образцы из ваших сообщений. Записи доступны в его других чатах.</p>
      {/if}
      {#if memory.error(bot)}<p role="alert">{memory.error(bot)}</p>{/if}
      {#each entries as entry (entry.id)}
        <div class="memory-entry">
          <button type="button" class="collection-row" onclick={()=>edit(entry)}>{entry.text}</button>
          {#if entry.changedAt}<small>{new Date(entry.changedAt).toLocaleString('ru-RU')}</small>{/if}
          {#if entry.origin}<small>{entry.origin}</small>{/if}
          {#if entry.source}
            {@const source=entry.source}
            <button type="button" class="button" onclick={()=>openSource(source.chat)}>Открыть источник</button>
          {/if}
        </div>
      {:else}
        <p class="hint">{registered && query ? 'Совпадений нет.' : 'Записей пока нет.'}</p>
      {/each}
    {:else}
      <p class="hint">Память выключена. Записи не добавляются в запрос и не обновляются.</p>
    {/if}
  {:else}
    <p class="hint">Сначала создайте бота в чате.</p>
  {/if}
</section>
<dialog class="memory-editor" bind:this={dialog} aria-label="Изменить факт бота">
  <form class="editor" onsubmit={e=>{e.preventDefault();save()}}>
    <h2>Запись памяти</h2>
    <label>Факт<textarea class="control-field" rows="8" bind:value={text} maxlength={maxMemoryText} required></textarea></label>
    {#if error}<p role="alert">{error}</p>{/if}
    <footer>{#if editing}<button type="button" disabled={busy} class="button danger" onclick={()=>save(true)}>Удалить факт</button>{/if}
      <button type="button" class="button" onclick={()=>dialog.close()}>Отмена</button>
      <button type="submit" disabled={busy} class="button">Сохранить факт</button></footer>
  </form>
</dialog>
<style>
  .memory-entry { display:flex; flex-wrap:wrap; align-items:center; gap:5px; margin-block:7px; }
  .memory-entry .collection-row { flex:1; min-width:140px; overflow-wrap:anywhere; }
  .memory-toggle { display:flex; gap:6px; align-items:center; }
  .memory-entry .collection-row { white-space:pre-wrap; text-align:start; }
</style>
