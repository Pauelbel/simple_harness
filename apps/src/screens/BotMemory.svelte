<script lang="ts">
  import { untrack } from 'svelte'
  import type { Bot } from '../lib/bot-history'
  import type { BotMemory } from '../lib/bot-memory.svelte'
  import type { MemoryEntry } from '../lib/bot-memory-store'
  import { maxMemoryText } from '../lib/bot-memory-extraction'
  let {bot, memory, toggle, openSource}:{
    bot:Bot|undefined; memory:BotMemory; toggle:(id:string, value:boolean)=>void; openSource:(id:string)=>void
  }=$props()
  let editing=$state<MemoryEntry>()
  let text=$state('')
  let error=$state('')
  let dialog:HTMLDialogElement
  const entries=$derived(memory.entries(bot))
  $effect(()=>{ const owner = bot; if(owner?.memoryEnabled) untrack(()=>memory.load(owner)) })
  function update(value:boolean) {
    if (!bot) return
    try { toggle(bot.id,value); error='' }
    catch (e) { error=String(e) }
  }
  function edit(entry:MemoryEntry) {
    editing=entry
    text=entry.text
    error=''
    dialog.showModal()
  }
  function save(remove=false) {
    if (!bot || !editing) return
    try { memory.change(bot,editing.id,remove?undefined:text); dialog.close(); error='' }
    catch (e) { error=String(e) }
  }
</script>

<section class="settings-content" aria-label="Долговременная память бота">
  <div class="settings-stack settings-form">
    {#if bot}
      <section class="settings-card">
        <h2>Память: {bot.title}</h2>
        <label class="settings-check"><input type="checkbox" role="switch" checked={bot.memoryEnabled}
          onchange={e=>update(e.currentTarget.checked)} /> Запоминать между чатами</label>
        {#if error}<p role="alert">{error}</p>{/if}
        {#if bot.memoryEnabled}
          <p class="hint">Бот сохраняет предпочтения, правила и образцы из ваших сообщений. Записи доступны в его других чатах.</p>
        {:else}
          <p class="hint">Память выключена. Записи не добавляются в запрос и не обновляются.</p>
        {/if}
      </section>
      {#if bot.memoryEnabled}
        <section class="settings-card">
          <h2>Записи</h2>
          {#if memory.error(bot)}<p role="alert">{memory.error(bot)}</p>{/if}
          {#each entries as entry (entry.id)}
            <div class="memory-entry">
              <button type="button" class="collection-row" onclick={()=>edit(entry)}>{entry.text}</button>
              <small>{new Date(entry.changedAt).toLocaleString('ru-RU')}</small>
              {#if entry.source}
                {@const source=entry.source}
                <button type="button" class="button" onclick={()=>openSource(source.chat)}>Открыть источник</button>
              {/if}
            </div>
          {:else}
            <p class="hint">Записей пока нет.</p>
          {/each}
        </section>
      {/if}
    {:else}
      <p class="hint">Сначала создайте бота в чате.</p>
    {/if}
  </div>
</section>
<dialog class="memory-editor" bind:this={dialog} aria-label="Изменить факт бота">
  <form class="editor" onsubmit={e=>{e.preventDefault();save()}}>
    <h2>Запись памяти</h2>
    <label>Факт<textarea class="control-field" rows="8" bind:value={text} maxlength={maxMemoryText} required></textarea></label>
    {#if error}<p role="alert">{error}</p>{/if}
    <footer><button type="button" class="button danger" onclick={()=>save(true)}>Удалить факт</button>
      <button type="button" class="button" onclick={()=>dialog.close()}>Отмена</button>
      <button type="submit" class="button primary">Сохранить факт</button></footer>
  </form>
</dialog>
<style>
  .memory-entry { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .memory-entry .collection-row { display: block; flex: 1 1 180px; min-width: 0; white-space: pre-wrap; }
</style>
