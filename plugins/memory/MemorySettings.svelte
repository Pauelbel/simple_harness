<script lang="ts">
  import { onMount } from 'svelte'
  // Keep the signed package independent of changes to the desktop confirmation form.
  import DeleteDialog from './DeleteDialog.svelte'
  import { memoryCategories, type MemoryCategory, type MemoryFact } from './memory.ts'
  import type { MemoryPlugin } from './index.ts'

  let { plugin, disabled = false }: { plugin: MemoryPlugin; disabled?: boolean } = $props()
  const id = $props.id()
  const labels: Record<MemoryCategory, string> = {
    about: 'О себе', career: 'Профессия и карьера', goals: 'Цели', preferences: 'Предпочтения',
  }
  let facts = $state<MemoryFact[]>([])
  let editing = $state<MemoryFact | null>(null)
  let category = $state<MemoryCategory>('about')
  let draft = $state('')
  let status = $state('')
  let loading = $state(true)
  let busy = $state(false)
  let unavailable = $state(false)
  let pendingDelete = ''
  let removeDialog: { open: (message: string) => Promise<void> }
  const locked = $derived(disabled || busy || loading || unavailable)

  async function load() {
    try { facts = await plugin.list(); unavailable = false }
    catch { status = 'Не удалось прочитать сохранённую память.'; unavailable = true }
    finally { loading = false }
  }
  onMount(() => { void load() })

  function edit(fact: MemoryFact) {
    editing = fact
    category = fact.category
    draft = fact.text
    status = ''
  }
  function cancel() {
    editing = null
    category = 'about'
    draft = ''
  }
  async function save(event: SubmitEvent) {
    event.preventDefault()
    if (locked || draft.trim().length < 5) return
    busy = true
    status = ''
    try {
      const saved = editing
        ? await plugin.edit(editing.id, category, draft)
        : await plugin.add(category, draft)
      if (!saved) { status = 'Не удалось сохранить факт. Проверь текст: дубли и секреты не сохраняются.'; return }
      cancel()
      await load()
      if (!unavailable) status = 'Факт сохранён.'
    } catch { status = 'Не удалось сохранить факт.' }
    finally { busy = false }
  }
  function confirmRemove(fact: MemoryFact) {
    pendingDelete = fact.id
    void removeDialog.open('Убрать этот факт из долговременной памяти? История чата не изменится.')
  }
  async function remove() {
    if (locked) throw Error("Сейчас удалить факт нельзя.")
    if (!await plugin.remove(pendingDelete)) throw Error("Факт не найден или память отключена.")
    if (editing?.id === pendingDelete) cancel()
    await load()
  }
</script>

<div class="settings-content">
  <section class="settings-card" aria-labelledby={id}>
    <div>
      <h2 id={id}>Память</h2>
      <p>Локальная модель автоматически запоминает устойчивые факты из чата. Здесь можно их посмотреть, исправить или удалить.</p>
    </div>
    {#if loading}<p role="status">Загружаю память…</p>
    {:else if !unavailable}
      {#each memoryCategories as group (group)}
        {@const entries = facts.filter(fact => fact.category === group)}
        <section class="category" aria-label={labels[group]}>
          <h3>{labels[group]}</h3>
          {#each entries as fact (fact.id)}
            <div class="fact">
              <span>{fact.text}</span>
              <button type="button" class="button" title="Открыть текст и категорию этого факта для правки." disabled={locked} onclick={() => edit(fact)}>Изменить</button>
              <button type="button" class="button" title="Открыть подтверждение удаления этого факта из памяти." disabled={locked} onclick={() => confirmRemove(fact)}>Удалить</button>
            </div>
          {:else}<p>Пока нет записей.</p>{/each}
        </section>
      {/each}
      <form onsubmit={save}>
        <h3>{editing ? 'Изменить факт' : 'Добавить факт'}</h3>
        <label>Категория
          <select class="control-field" aria-describedby={id + "-category-help"} disabled={locked} bind:value={category}>
            {#each memoryCategories as group (group)}<option value={group}>{labels[group]}</option>{/each}
          </select>
        </label>
        <p id={id + "-category-help"}>Выбери, к чему относится факт, чтобы потом было легче его найти.</p>
        <label>Факт
          <textarea class="control-field" aria-describedby={id + "-text-help"} disabled={locked} maxlength={240} minlength={5} required bind:value={draft}></textarea>
        </label>
        <p id={id + "-text-help"}>От 5 до 240 символов. Например: «Предпочитаю короткие ответы». Не добавляй пароли и контакты.</p>
        <div class="actions">
          <button class="button primary" title="Сохранить текст в выбранной категории на этом устройстве." disabled={locked || draft.trim().length < 5}>Сохранить факт</button>
          {#if editing}<button type="button" class="button" title="Закрыть правку и сохранить прежнюю версию факта." disabled={locked} onclick={cancel}>Отмена</button>{/if}
        </div>
      </form>
    {/if}
    {#if status}<p role="status">{status}</p>{/if}
  </section>
  <DeleteDialog bind:this={removeDialog} heading="Удалить факт?" onDelete={remove} />
</div>

<style>
  h2,h3,p { margin:0; }
  h2 { font-size:17px; }
  h3 { font-size:13px; font-weight:600; }
  p { color:var(--muted); font-size:12px; line-height:1.45; }
  .category,form { display:grid; gap:7px; padding-top:9px; border-top:1px solid var(--border); }
  .fact { display:flex; flex-wrap:wrap; align-items:center; gap:6px; font-size:13px; }
  .fact span { flex:1 1 11rem; overflow-wrap:anywhere; }
  label { display:grid; gap:4px; font-size:12px; }
  textarea { min-height:54px; resize:vertical; }
  .actions { display:flex; flex-wrap:wrap; gap:6px; }
</style>
