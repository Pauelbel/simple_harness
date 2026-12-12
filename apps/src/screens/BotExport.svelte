<script lang="ts">
  import {invoke} from '@tauri-apps/api/core'
  import type {Bot} from '../lib/bot-history'
  let {bot,chat,draftExportAvailable=false}:{bot:Bot;chat:string;draftExportAvailable?:boolean}=$props()
  let reviewed=$state(''),status=$state(''),busy=$state(false)
  let includeDraft=$state(false)
  function args(){
    const {id,name,title,description,memoryEnabled,contextWindow,providerWindow}=bot
    return {binding:{botId:id,chatId:chat},settings:{...(draftExportAvailable && includeDraft?{includeScriptDraft:true}:{}),name,title,description,memoryEnabled,contextWindow,providerWindow}}
  }
  async function preview(){
    busy=true
    status=''
    try{reviewed=await invoke<string>('chat_preview_bot_export',args())}
    catch(e){status=String(e)}finally{busy=false}
  }
  async function save(){
    busy=true
    try{
      const saved=await invoke<boolean>('chat_save_bot_export',{...args(),reviewed})
      status=saved?'Экспорт бота записан.':'Сохранение отменено.'
    }catch(e){status=String(e)}finally{reviewed='';busy=false}
  }
</script>
<details>
  <summary>Экспорт бота</summary>
  <p>Настройки, личная память и опубликованные текстовые навыки выбранного бота. Проверьте весь текст перед сохранением: фильтр может пропустить конфиденциальные сведения.</p>
  {#if reviewed}
    <pre style="white-space:pre-wrap;overflow-wrap:anywhere;max-height:18rem;overflow:auto">{reviewed}</pre>
    <button class="button" type="button" disabled={busy} onclick={save}>Подтвердить и сохранить JSON</button>
    <button class="button" type="button" disabled={busy} onclick={()=>{reviewed='';status='Экспорт отменён.'}}>Отменить экспорт</button>
  {:else}
    {#if draftExportAvailable}<label><input type="checkbox" disabled={busy} bind:checked={includeDraft}/> Включить сохранённый черновик скрипта</label>{/if}
    <button class="button" type="button" disabled={busy} onclick={preview}>Просмотреть экспорт бота</button>
  {/if}
  {#if status}<p role="status">{status}</p>{/if}
</details>
