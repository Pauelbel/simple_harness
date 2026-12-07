<script lang="ts">
  import { sections, type Memory, type Target } from '../lib/memory.svelte'
  import Icon from '../lib/WorkspaceIcon.svelte'
  let { memory }: { memory: Memory } = $props()
  let draft = $state<{ target: Target; previous: string; text: string }>()
  let error = $state('')
  let dialog: HTMLDialogElement
  function edit(target: Target, previous = '') {
    draft = { target, previous, text: previous }
    error = ''
    dialog.showModal()
  }
  async function save(remove = false) {
    if (!draft) return
    try {
      await memory.change(draft.target, draft.previous, remove ? '' : draft.text)
      dialog.close()
    } catch (reason) { error = reason instanceof Error ? reason.message : String(reason) }
  }
</script>

<div class="settings-content">
  <div class="collection">
    <p class="hint">Важные факты из разговора сохраняются автоматически. Общая память учитывается со следующего сообщения.</p>
    {#if memory.analyzing}<p class="hint" role="status">Проверяю, есть ли в разговоре новые факты…</p>{/if}
    {#if memory.error}
      <p role="alert">{memory.error}</p>
      <button class="button" onclick={memory.reload}>Обновить</button>
    {/if}
    {#each sections as section}
      <section>
        <header>
          <div><h2>{section.name}</h2><small>{section.hint}</small></div>
          <span class="counter">{memory.size(section.id)} / {section.limit}</span>
          <button class="button" disabled={memory.busy} aria-label={'Добавить в «' + section.name + '»'}
            onclick={() => edit(section.id)}><Icon name="plus" size={15} />Добавить</button>
        </header>
        {#each memory.entries(section.id) as entry}
          <button class="collection-row" disabled={memory.busy} onclick={() => edit(section.id, entry)}>
            <Icon name={section.id === 'user' ? 'person' : 'memory'} size={18} />
            <span>{entry}</span><Icon name="edit" size={15} />
          </button>
        {:else}
          <p class="empty-row">Записей пока нет</p>
        {/each}
      </section>
    {/each}
  </div>
</div>
<dialog bind:this={dialog} aria-label="Запись памяти">
  {#if draft}
    <form class="editor" onsubmit={e => { e.preventDefault(); void save() }}>
      <label>Запись<textarea rows="4" bind:value={draft.text} required maxlength="2200"></textarea></label>
      {#if error}<p role="alert">{error}</p>{/if}
      <footer>
        {#if draft.previous}<button class="button quiet danger" type="button" disabled={memory.busy} onclick={() => save(true)}>Удалить</button>{/if}
        <button class="button" type="button" onclick={() => dialog.close()}>Отмена</button>
        <button class="button primary" type="submit" disabled={memory.busy || !draft.text.trim()}>Сохранить</button>
      </footer>
    </form>
  {/if}
</dialog>

<style>
  section { margin-top: 26px; }
  .counter { font-size: 12px; color: var(--muted); margin-left: auto; }
  .empty-row { color: var(--muted); padding: 22px; text-align: center; border: 1px dashed var(--border); border-radius: 12px; font-size: 14px; }
  .collection-row span { white-space: pre-wrap; }
</style>
