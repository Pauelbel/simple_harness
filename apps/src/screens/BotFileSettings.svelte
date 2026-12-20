<script lang="ts">
  import { untrack } from 'svelte'
  import { invoke } from '@tauri-apps/api/core'
  let {botId}: {botId:string} = $props()
  type Root={path:string;writable:boolean}
  let roots=$state<Root[]>([])
  let ask=$state(true)
  let busy=$state(false)
  let error=$state('')
  let saved=$state('')
  $effect(()=>{const id=botId; untrack(()=>void load(id))})
  async function load(id:string) {
    busy=true; error=''; saved=''
    try {
      const policy=await invoke<{roots:Root[];ask:boolean}>('chat_file_policy',{bot:id})
      if(id===botId){roots=policy.roots; ask=policy.ask}
    } catch (e){if(id===botId) error=String(e)}
    finally {if(id===botId) busy=false}
  }
  async function add() {
    busy=true; error=''
    try {
      const path=await invoke<string|null>('chat_choose_file_root')
      if(path&&!roots.some(r=>r.path===path)){roots=[...roots,{path,writable:false}];saved=''}
    } catch(e){error=String(e)}
    finally{busy=false}
  }
  async function save() {
    busy=true; error=''; saved=''
    try {
      await invoke('chat_save_file_policy',{bot:botId,policy:{roots:$state.snapshot(roots),ask}})
      saved='Права сохранены.'
    } catch(e){error=String(e)}
    finally{busy=false}
  }
</script>

<details class="settings-group">
  <summary>Файлы и разрешения</summary>
  <div class="settings-body">
    <p class="hint">Инструменты доступны с локальной моделью без вложений. Вложенная папка использует собственные права. Служебные папки закрыты.</p>
    <p class="hint">Например, попросите бота обработать отчёт в Python и сохранить способ как навык. Для скрипта бот берёт копии выбранных входных файлов. Готовый файл можно проверить перед сохранением.</p>
    {#each roots as root,index (root.path)}
      <div class="folder-grant">
        <span title={root.path}>{root.path}</span>
        <select class="control-field" aria-label={'Доступ: '+root.path} bind:value={root.writable} disabled={busy} onchange={()=>saved=''}>
          <option value={false}>Только чтение</option><option value={true}>Чтение и редактирование</option>
        </select>
        <button type="button" class="button" disabled={busy} aria-label={'Отозвать: '+root.path}
          onclick={()=>{roots=roots.filter((_,i)=>i!==index); saved=''}}>Убрать</button>
      </div>
    {:else}
      <p class="hint">Нет разрешённых папок.</p>
    {/each}
    <label class="settings-check"><input type="checkbox" role="switch" bind:checked={ask} disabled={busy} onchange={()=>saved=''} /> Спрашивать перед обычным изменением</label>
    <p class="hint">Сетевые запросы, установка библиотек, сохранение скриптов, навыков и защищённых конфигураций требуют разового разрешения.</p>
    <div class="settings-actions">
      <button type="button" class="button" disabled={busy} onclick={add}>Добавить папку</button>
      <button type="button" class="button primary" disabled={busy} onclick={save}>Сохранить права</button>
    </div>
    {#if error}<p role="alert">{error}</p>{/if}
    {#if saved}<p role="status">{saved}</p>{/if}
  </div>
</details>

<style>
  .folder-grant { display:grid; grid-template-columns:minmax(0,1fr) auto; gap:6px; }
  .folder-grant span { grid-column:1/-1; overflow-wrap:anywhere; }
  .folder-grant + .folder-grant { border-top:1px solid var(--border); padding-top:8px; }
</style>
