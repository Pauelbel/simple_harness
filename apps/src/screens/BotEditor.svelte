<script lang="ts">
  import { tick } from 'svelte'
  import { invoke, isTauri } from '@tauri-apps/api/core'
  import BotAvatarPicker from './BotAvatarPicker.svelte'
  import { defaultAvatar, validAvatar, type BotAvatar } from '../lib/bot-avatar'
  import { instructions } from "../lib/dialogues.svelte"
  import BotSchedule from './BotSchedule.svelte'
  import { promptDiff } from '../lib/prompt-diff'
  import BotLimits from './BotLimits.svelte'
  import BotExport from './BotExport.svelte'
  import BotScriptDraft from './BotScriptDraft.svelte'
  import BotActivity from './BotActivity.svelte'
  import BotFileSettings from './BotFileSettings.svelte'
  import { budgetFor, type BudgetTuning } from '../lib/context-budget'
  import type { Bot, BotFields } from '../lib/bot-history'
  import { modelId, type ModelLibrary } from '../lib/model-library.svelte'
  let {save, library, bots,systemPrompt,openChat}: {openChat:(bot:string,chat:string)=>boolean;systemPrompt:string;save:(fields:BotFields, id?:string, model?:string, contextWindow?:number, providerWindow?:number,tuning?:BudgetTuning)=>Promise<void>; library:ModelLibrary; bots:Bot[]} = $props()
  let dialog: HTMLDialogElement
  let editing = $state<string>()
  const owner=$derived(bots.find(b=>b.id===editing))
  let consultantId=$state('')
  let proposal=$state(''), original=$state(''), proposing=$state(false)
  let versions=$state<string[]>([])
  async function propose(){
    const selected=model ? library.saved.find(p=>modelId(p)===model) : library.selected
    if(!selected?.model || selected.compatible){error='Выберите локальную модель.';return}
    const generation=opening
    const source=description
    proposing=true
    try{
      const result=await invoke<string>('chat_prompt_proposal',{server:selected.server,model:selected.model,original:source})
      if(opening===generation && description===source){original=source;proposal=result}
    }catch(e){if(opening===generation)error=String(e)}finally{if(opening===generation)proposing=false}
  }
  let registeredChat = $state<string>()
  let registered = $state(false)
  let advanced = $state(false)
  let opening = $state(0)
  let contextWindow = $state<number|undefined>(32768)
  let providerWindow = $state<number|undefined>()
  let avatar = $state<BotAvatar>({...defaultAvatar})
  let tuning = $state<BudgetTuning>({})
  const preset = $derived.by(() => {
    try { return budgetFor(contextWindow, undefined, {reserve:tuning.reserve, trigger:tuning.trigger}) }
    catch { return undefined }
  })
  let name = $state(''), title = $state(''), description = $state(''), model = $state(''), error = $state('')
  export async function open(bot?: Bot, showAdvanced = false) {
    consultantId=bot?.consultantId ?? ''
    versions=bot?.promptVersions ?? []
    proposal=original=''
    proposing=false
    registeredChat = bot?.registeredChatId
    registered = !!bot?.registeredChatId
    editing = bot?.id
    advanced = showAdvanced
    opening += 1
    avatar = validAvatar(bot?.avatar)
    name = bot?.name ?? ''
    title = bot?.title ?? ''
    description = bot?.description ?? ''
    model = bot?.modelId ?? ''
    contextWindow = bot?.contextWindow ?? 32768
    providerWindow = bot?.providerWindow
    tuning = {...bot?.tuning}
    error = ''
    await tick()
    dialog.showModal()
    dialog.scrollTop = 0
  }
  function scheduleMemory(owner:Bot){
    const budget=budgetFor(owner.contextWindow,owner.providerWindow,owner.tuning)
    return {provider:library.embedding ? {server:library.embedding.server,model:library.embedding.model}:null,memoryLimit:budget.memoryLimit,inputLimit:budget.maximum}
  }
  let saving = $state(false)
  async function editDependencyMode(automatic:boolean) {
    try { await invoke('chat_edit_dependency_mode', {bot:editing, automatic}) }
    catch (e) { error = String(e) }
  }
  async function submit(e:SubmitEvent) {
    e.preventDefault()
    if (saving) return
    saving = true
    try { await save({ name, title, description, consultantId, avatar:$state.snapshot(avatar) }, editing, model || undefined, editing ? contextWindow : undefined, editing ? providerWindow : undefined, editing ? $state.snapshot(tuning) : undefined); dialog.close() }
    catch (e) { error = e instanceof Error ? e.message : String(e) }
    finally { saving = false }
  }
</script>

<dialog class="bot-dialog" bind:this={dialog} aria-label={editing ? 'Настройки бота' : 'Новый бот'}>
  <form class="bot-editor" onsubmit={submit}>
    <h2>{editing ? 'Настройки бота' : 'Новый бот'}</h2>
    <BotAvatarPicker bind:value={avatar}/>
    <label>Имя<input class="control-field" bind:value={name} maxlength="64" required placeholder="Например, QA" /></label>
    <label>Заголовок<input class="control-field" bind:value={title} maxlength="80" required placeholder="Например, QA-дайджест" /></label>
    <label>Описание<textarea class="control-field" bind:value={description} maxlength="4000" required rows="13" placeholder="Например, собирай практические материалы по тестированию"></textarea></label>
    {#if editing}
      <details class="advanced" bind:open={advanced}>
        <summary>Дополнительные настройки</summary>
        <div class="advanced-fields">
          <label>Модель бота<select class="control-field" bind:value={model}>
        <option value="">Модель приложения</option>
        {#if model && !library.saved.some(p => modelId(p) === model)}<option value={model}>Сохранённая модель недоступна</option>{/if}
        {#each library.saved as p (modelId(p))}<option value={modelId(p)}>{p.model} · {p.server}</option>{/each}
      </select></label>
      <label>Рабочее окно, токенов<input type="number" class="control-field" min="1024" max="131072" step="1" bind:value={contextWindow} required /></label>
      <label>Фактическое окно модели, если известно<input type="number" class="control-field" min="1024" max="131072" step="1" bind:value={providerWindow} placeholder="Например, 65536" /></label>
      <details>
        <summary>Порог и лимиты сжатия</summary>
        <p class="hint">Подсказки показывают значения по умолчанию для рабочего окна, в токенах. Очистите поле, чтобы вернуть это значение.</p>
        <label>Начать сжатие при<input type="number" class="control-field" min="128" placeholder={String(preset?.trigger ?? '')} bind:value={tuning.trigger} /></label>
        <label>Цель после сжатия<input type="number" class="control-field" min="64" placeholder={String(preset?.target ?? '')} bind:value={tuning.target} /></label>
        <label>Резерв ответа<input type="number" class="control-field" min="64" max="4096" placeholder={String(preset?.reserve ?? '')} bind:value={tuning.reserve} /></label>
        <label>Лимит резюме<input type="number" class="control-field" min="64" max="2048" placeholder={String(preset?.summaryLimit ?? '')} bind:value={tuning.summaryLimit} /></label>
        <label>Лимит подмешивания памяти<input type="number" class="control-field" min="64" max="65536" placeholder={String(preset?.memoryLimit ?? '')} bind:value={tuning.memoryLimit} /></label>
      </details>
          {#if registered && isTauri()}
            <label>Консультант при двух ошибках<select class="control-field" bind:value={consultantId}>
              <option value="">Отключён</option>
              {#each bots.filter(b=>b.id!==editing && b.registeredChatId) as b}<option value={b.id}>{b.name}</option>{/each}
            </select></label>
            <p class="hint">Консультант получит только сообщение о двух ошибках и вернёт текстовый совет.</p>
            <details><summary>Редакции инструкции бота</summary>
              <button type="button" class="button" disabled={proposing} onclick={propose}>Предложить правку описания</button>
              {#if proposal && original===description}
                {@const diff=promptDiff(original,proposal)}
                <p>Текущая редакция</p><pre>{diff.prefix}<del>{diff.removed}</del>{diff.suffix}</pre>
                <p>Предложение</p><pre>{diff.prefix}<ins>{diff.added}</ins>{diff.suffix}</pre>
                <button type="button" class="button" onclick={()=>{description=proposal;proposal=''}}>Принять в черновик</button>
                <button type="button" class="button" onclick={()=>proposal=''}>Отклонить</button>
              {/if}
              {#each versions as version,i}<details><summary>Версия {i+1}</summary><pre>{version}</pre></details>{/each}
            </details>
            {#if registeredChat && owner}{#key opening}
              <BotLimits bot={owner.id} chat={registeredChat}/>
              <BotExport bot={owner} chat={registeredChat}/>
              {#key owner.id + registeredChat}<BotScriptDraft bot={owner.id} chat={registeredChat}/>{/key}
              <BotSchedule bot={owner.id} chat={registeredChat} profile={owner.modelId ? library.saved.find(p=>modelId(p)===owner.modelId) : library.selected}
                system={instructions(systemPrompt,owner.description)} memorySearch={owner.memoryEnabled ? scheduleMemory(owner) : undefined}/>
            {/key}{/if}
            {#if registeredChat}{#key opening}<BotActivity bot={editing} chat={registeredChat} openChat={(bot,id)=>{if(!openChat(bot,id))return false;dialog.close();return true}}/>{/key}{/if}
            <fieldset>
              <legend>Установка пакетов (pip)</legend>
              <p class="hint">Выберите правило для будущих задач и подтвердите его в системном окне. Запуск скриптов и установка через новый маршрут пока отключены.</p>
              <button type="button" class="button" onclick={() => editDependencyMode(false)}>Подтверждать</button>
              <button type="button" class="button" onclick={() => editDependencyMode(true)}>Автоматически</button>
            </fieldset>
          {/if}
          {#if isTauri()}{#key opening}<BotFileSettings botId={editing}/>{/key}{/if}
        </div>
      </details>
    {/if}
    {#if error}<p role="alert">{error}</p>{/if}
    <footer><button type="button" class="button" onclick={() => dialog.close()}>Отмена</button>
      <button type="submit" disabled={saving} class="button">{editing ? 'Сохранить бота' : 'Создать бота'}</button></footer>
  </form>
</dialog>

<style>
  :global(.app-frame) .bot-dialog { width:min(600px,calc(100vw - 24px)); max-height:calc(100dvh - 16px);
    padding:10px 20px; overflow:auto; }
  .bot-editor { width:100%; min-width:0; display:grid; grid-template-columns:minmax(0,1fr); gap:5px; }
  .advanced-fields { display:grid; gap:7px; padding-top:7px; }
  .advanced summary { cursor:pointer; width:fit-content; }
  .advanced summary:focus-visible { outline:1px solid var(--accent); }
  .bot-editor h2 { margin:0 0 4px; }
  .bot-editor label { display:grid; min-width:0; gap:4px; font-size:13px; }
  .bot-editor textarea { width:100%; resize:vertical; line-height:16px; padding-block:5px; }
  @supports (field-sizing:content) {
    .bot-editor textarea { field-sizing:content; min-height:calc(13lh + 12px); }
  }
</style>
