<script lang="ts">
  import {invoke} from '@tauri-apps/api/core'
  import {checkScriptContract} from '../lib/script-contract'
  let {bot,chat}:{bot:string;chat:string}=$props()
  let body=$state(''), loaded=$state(false), busy=$state(false), status=$state('')
  async function load(){
    busy=true
    try{
      body=await invoke<string>('chat_read_script_draft',{binding:{botId:bot,chatId:chat}})
      loaded=true
      status=''
    }catch{status='Не удалось открыть черновик.'}finally{busy=false}
  }
  async function save(){
    busy=true
    try{
      await invoke('chat_save_script_draft',{binding:{botId:bot,chatId:chat},body})
      status='Черновик сохранён.'
    }catch(e){status=String(e)}finally{busy=false}
  }
</script>
<details>
  <summary>Локальный черновик скрипта</summary>
  <p class="hint">Текст до 16 КиБ хранится у выбранного бота. Черновик исключён из экспорта и недоступен модели.</p>
  {#if loaded}
    <details><summary>Пример первой строки</summary><code>{'# script-contract: {"version":1,"script_version":"1.0.0","input_schema":{"type":"string"},"output_schema":{"type":"string"},"dependencies":{},"permissions":[]}'}</code></details>
    <label>Текст черновика<textarea class="control-field" bind:value={body} disabled={busy} oninput={()=>status=''}></textarea></label>
    <button class="button" type="button" disabled={busy} onclick={()=>status=checkScriptContract(body)}>Проверить контракт</button>
    <button class="button" type="button" disabled={busy} onclick={save}>Сохранить черновик скрипта</button>
  {:else}
    <button class="button" type="button" disabled={busy} onclick={load}>Открыть черновик скрипта</button>
  {/if}
  {#if status}<p role="status">{status}</p>{/if}
</details>
