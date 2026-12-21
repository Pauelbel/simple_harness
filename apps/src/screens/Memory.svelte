<script lang="ts">
  import { tick } from 'svelte'
  import { sections, type Memory, type Target } from '../lib/memory.svelte'
  import Icon from '../lib/Icon.svelte'
  let { memory, session }: { memory: Memory; session?: string } = $props()
  let draft = $state<{ target: Target; previous: string; text: string }>()
  const capacity = $derived(draft ? memory.capacity(draft.target, draft.previous) : 0)
  const remaining = $derived(capacity - Array.from(draft?.text.trim() ?? '').length)
  const plural = new Intl.PluralRules('ru')
  function symbols(count: number) {
    const form = plural.select(count)
    return count + (form === 'one' ? ' символ' : form === 'few' ? ' символа' : ' символов')
  }
  let error = $state('')
  let dialog: HTMLDialogElement
  async function edit(target: Target, previous = '') {
    draft = { target, previous, text: previous }
    error = ''
    await tick()
    dialog.showModal()
  }
  async function save(remove = false) {
    if (!draft || (!remove && (remaining < 0 || !draft.text.trim()))) return
    try {
      await memory.change(draft.target, draft.previous, remove ? '' : draft.text)
      dialog.close()
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason)
      await memory.reload()
    }
  }
</script>

<div class="settings-content">
  <div class="settings-stack collection">
    <div class="memory-intro">
      <strong>{session ?? 'Для всех проектов и сеансов'}</strong>
      <p class="hint">{session
        ? 'Эти записи доступны модели только в этом сеансе. Например, напишите в чате «Запомни, что дедлайн в пятницу».'
        : 'Эти записи доступны модели в каждом сеансе. Добавьте их здесь или напишите «Запомни для всех, что я предпочитаю короткие ответы».'}</p>
    </div>
    {#if memory.analyzing}<p class="hint" role="status">Проверяю, есть ли в разговоре новые факты…</p>{/if}
    {#if memory.error}
      <p role="alert">{memory.error}</p>
      <button class="button" onclick={memory.reload}>Обновить</button>
    {/if}
    {#each sections as section}
      <section class="settings-card">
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
          <p class="hint empty-row">Записей пока нет</p>
        {/each}
      </section>
    {/each}
  </div>
</div>
<dialog class="memory-editor" bind:this={dialog} aria-label="Запись памяти">
  {#if draft}
    <form class="editor" onsubmit={e => { e.preventDefault(); void save() }}>
      <label>Запись<textarea rows="4" bind:value={draft.text} required aria-describedby="entry-limit"
        aria-invalid={remaining < 0} oninput={() => error = ''}></textarea></label>
      <span id="entry-limit" role="status" class="hint" class:danger={remaining < 0 || capacity < 1}>
        {#if capacity < 1}Раздел заполнен. Сократите другую запись или удалите устаревшие сведения.
        {:else if remaining < 0}Сократите запись на {symbols(-remaining)}.
        {:else}{plural.select(remaining) === 'one' ? 'Остался' : 'Осталось'} {symbols(remaining)}.{/if}
      </span>
      {#if error}<p role="alert">{error}</p>{/if}
      <footer>
        {#if draft.previous}<button class="button quiet danger" type="button" disabled={memory.busy} onclick={() => save(true)}>Удалить</button>{/if}
        <button class="button" type="button" onclick={() => dialog.close()}>Отмена</button>
        <button class="button primary" type="submit" disabled={memory.busy || remaining < 0 || !draft.text.trim()}>Сохранить</button>
      </footer>
    </form>
  {/if}
</dialog>

<style>
  .memory-intro { display: grid; gap: 5px; overflow-wrap: anywhere; }
  .memory-intro strong { font-size: 14px; font-weight: 600; }
  .counter { font-size: 12px; color: var(--muted); margin-left: auto; }
  .empty-row { padding-top: 8px; border-top: 1px solid var(--border); }
  .collection-row span { white-space: pre-wrap; }
</style>
