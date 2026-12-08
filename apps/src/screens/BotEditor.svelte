<script lang="ts">
  import { tick } from 'svelte'
  import type { Bot, BotFields } from '../lib/bot-history'
  import { modelId, type ModelLibrary } from '../lib/model-library.svelte'
  let {save, library}: {save:(fields:BotFields, id?:string, model?:string, contextWindow?:number, providerWindow?:number)=>void; library:ModelLibrary} = $props()
  let dialog: HTMLDialogElement
  let editing = $state<string>()
  let contextWindow = $state<number|undefined>(32768)
  let providerWindow = $state<number|undefined>()
  let name = $state(''), title = $state(''), description = $state(''), model = $state(''), error = $state('')
  export async function open(bot?: Bot) {
    editing = bot?.id
    name = bot?.name ?? ''
    title = bot?.title ?? ''
    description = bot?.description ?? ''
    model = bot?.modelId ?? ''
    contextWindow = bot?.contextWindow ?? 32768
    providerWindow = bot?.providerWindow
    error = ''
    await tick()
    dialog.showModal()
  }
  function submit(e:SubmitEvent) {
    e.preventDefault()
    try { save({ name, title, description }, editing, model || undefined, editing ? contextWindow : undefined, editing ? providerWindow : undefined); dialog.close() }
    catch (e) { error = e instanceof Error ? e.message : String(e) }
  }
</script>

<dialog bind:this={dialog} aria-label={editing ? 'Настройки бота' : 'Новый бот'}>
  <form class="bot-editor" onsubmit={submit}>
    <h2>{editing ? 'Настройки бота' : 'Новый бот'}</h2>
    <label>Имя<input class="control-field" bind:value={name} maxlength="64" required placeholder="Например, QA" /></label>
    <label>Заголовок<input class="control-field" bind:value={title} maxlength="80" required placeholder="Например, QA-дайджест" /></label>
    <label>Описание<textarea class="control-field" bind:value={description} maxlength="4000" required rows="4" placeholder="Например, собирай практические материалы по тестированию"></textarea></label>
    {#if editing}
      <label>Модель бота<select class="control-field" bind:value={model}>
        <option value="">Модель приложения</option>
        {#if model && !library.saved.some(p => modelId(p) === model)}<option value={model}>Сохранённая модель недоступна</option>{/if}
        {#each library.saved as p (modelId(p))}<option value={modelId(p)}>{p.model} · {p.server}</option>{/each}
      </select></label>
      <label>Рабочее окно, токенов<input type="number" class="control-field" min="1024" max="131072" step="1" bind:value={contextWindow} required /></label>
      <label>Фактическое окно модели, если известно<input type="number" class="control-field" min="1024" max="131072" step="1" bind:value={providerWindow} placeholder="Например, 65536" /></label>
    {/if}
    {#if error}<p role="alert">{error}</p>{/if}
    <footer><button type="button" class="button" onclick={() => dialog.close()}>Отмена</button>
      <button type="submit" class="button">{editing ? 'Сохранить бота' : 'Создать бота'}</button></footer>
  </form>
</dialog>

<style>
  .bot-editor { width:min(340px,75vw); display:grid; gap:9px; }
  .bot-editor h2 { margin:0 0 4px; }
  .bot-editor label { display:grid; gap:4px; font-size:13px; }
  .bot-editor textarea { resize:vertical; }
</style>