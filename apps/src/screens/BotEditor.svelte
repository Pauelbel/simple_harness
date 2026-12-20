<script lang="ts">
  import { tick } from 'svelte'
  import { isTauri } from '@tauri-apps/api/core'
  import BotAvatarPicker from './BotAvatarPicker.svelte'
  import { defaultAvatar, validAvatar, type BotAvatar } from '../lib/bot-avatar'
  import BotFileSettings from './BotFileSettings.svelte'
  import { budgetFor, type BudgetTuning } from '../lib/context-budget'
  import type { Bot, BotFields } from '../lib/bot-history'
  import { modelId, type ModelLibrary } from '../lib/model-library.svelte'
  let {save, library}: {save:(fields:BotFields, id?:string, model?:string, contextWindow?:number, providerWindow?:number,tuning?:BudgetTuning)=>void; library:ModelLibrary} = $props()
  let dialog: HTMLDialogElement
  let editing = $state<string>()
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
  function submit(e:SubmitEvent) {
    e.preventDefault()
    try { save({ name, title, description, avatar:$state.snapshot(avatar) }, editing, model || undefined, editing ? contextWindow : undefined, editing ? providerWindow : undefined, editing ? $state.snapshot(tuning) : undefined); dialog.close() }
    catch (e) { error = e instanceof Error ? e.message : String(e) }
  }
</script>

<dialog class="bot-dialog" bind:this={dialog} aria-label={editing ? 'Настройки бота' : 'Новый бот'}>
  <form class="bot-editor settings-form" onsubmit={submit}>
    <h2>{editing ? 'Настройки бота' : 'Новый бот'}</h2>
    <BotAvatarPicker bind:value={avatar}/>
    <div class="settings-grid">
      <label class="settings-field">Имя<input class="control-field" bind:value={name} maxlength="64" required placeholder="Например, QA" /></label>
      <label class="settings-field">Заголовок<input class="control-field" bind:value={title} maxlength="80" required placeholder="Например, QA-дайджест" /></label>
    </div>
    <label class="settings-field">Описание<textarea class="control-field" bind:value={description} maxlength="4000" required rows="13" placeholder="Например, собирай практические материалы по тестированию"></textarea></label>
    {#if editing}
      <details class="settings-group" bind:open={advanced}>
        <summary>Дополнительные настройки</summary>
        <div class="settings-body">
          <label class="settings-field">Модель бота<select class="control-field" bind:value={model}>
            <option value="">Модель приложения</option>
            {#if model && !library.saved.some(p => modelId(p) === model)}<option value={model}>Сохранённая модель недоступна</option>{/if}
            {#each library.saved as p (modelId(p))}<option value={modelId(p)}>{p.model} · {p.server}</option>{/each}
          </select></label>
          <div class="settings-grid">
            <label class="settings-field">Рабочее окно, токенов<input type="number" class="control-field" min="1024" max="131072" step="1" bind:value={contextWindow} required /></label>
            <label class="settings-field">Фактическое окно модели, если известно<input type="number" class="control-field" min="1024" max="131072" step="1" bind:value={providerWindow} placeholder="Например, 65536" /></label>
          </div>
          <details class="settings-group">
            <summary>Порог и лимиты сжатия</summary>
            <div class="settings-body">
              <p class="hint">Подсказки показывают значения по умолчанию для рабочего окна, в токенах. Очистите поле, чтобы вернуть это значение.</p>
              <div class="settings-grid">
                <label class="settings-field">Начать сжатие при<input type="number" class="control-field" min="128" placeholder={String(preset?.trigger ?? '')} bind:value={tuning.trigger} /></label>
                <label class="settings-field">Цель после сжатия<input type="number" class="control-field" min="64" placeholder={String(preset?.target ?? '')} bind:value={tuning.target} /></label>
                <label class="settings-field">Резерв ответа<input type="number" class="control-field" min="64" max="4096" placeholder={String(preset?.reserve ?? '')} bind:value={tuning.reserve} /></label>
                <label class="settings-field">Лимит резюме<input type="number" class="control-field" min="64" max="2048" placeholder={String(preset?.summaryLimit ?? '')} bind:value={tuning.summaryLimit} /></label>
                <label class="settings-field">Лимит подмешивания памяти<input type="number" class="control-field" min="64" max="65536" placeholder={String(preset?.memoryLimit ?? '')} bind:value={tuning.memoryLimit} /></label>
              </div>
            </div>
          </details>
          {#if isTauri()}{#key opening}<BotFileSettings botId={editing}/>{/key}{/if}
        </div>
      </details>
    {/if}
    {#if error}<p role="alert">{error}</p>{/if}
    <footer class="settings-actions">
      <button type="button" class="button" onclick={() => dialog.close()}>Отмена</button>
      <button type="submit" class="button primary">{editing ? 'Сохранить бота' : 'Создать бота'}</button>
    </footer>
  </form>
</dialog>

<style>
  :global(.app-frame) .bot-dialog { width:min(640px,calc(100vw - 24px)); max-height:calc(100dvh - 16px);
    padding:10px 14px; overflow:auto; }
  .bot-editor { width:100%; min-width:0; display:grid; grid-template-columns:minmax(0,1fr); gap:8px; }
  .bot-editor textarea { width:100%; resize:vertical; line-height:16px; padding-block:5px; }
  @supports (field-sizing:content) {
    .bot-editor textarea { field-sizing:content; min-height:calc(13lh + 12px); }
  }
</style>
