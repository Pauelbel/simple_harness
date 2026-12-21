<script lang="ts">
  import type { Skill, Skills } from '../lib/skills.svelte'
  import Icon from '../lib/Icon.svelte'
  import { onMount } from 'svelte'
  let { skills, createSkill }: { skills: Skills; createSkill: boolean } = $props()
  onMount(() => { if (createSkill && !skills.error && !skills.draft) edit() })
  const draft = $derived(skills.draft)
  let error = $state('')
  let dialog: HTMLDialogElement
  function edit(item?: Skill) {
    skills.draft = item ? { ...item } : { id: '', name: '', description: '', body: '' }
    error = ''
  }
  function save() {
    if (!draft) return
    try { skills.save(draft); skills.draft = undefined }
    catch (reason) { error = reason instanceof Error ? reason.message : String(reason) }
  }
  function remove() {
    if (!draft) return
    try { skills.remove(draft.id); skills.draft = undefined }
    catch { error = 'Не удалось удалить навык.' }
    dialog.close()
  }
</script>

<div class="settings-content">
  <div class="settings-card collection">
    <header>
      <h2>Мои навыки</h2>
      <button class="button primary" onclick={() => edit()} disabled={!!draft || !!skills.error}>
        <Icon name="plus" size={16} />Новый навык
      </button>
    </header>
    {#if skills.error}<p role="alert">{skills.error}</p>{/if}
    {#if draft}
      <form class="editor" onsubmit={event => { event.preventDefault(); save() }}>
        <div class="settings-grid">
          <label>Название<input maxlength="60" required bind:value={draft.name} placeholder="Редактор" {@attach field => field.focus()} /></label>
          <label>Когда применять<input maxlength="240" bind:value={draft.description} placeholder="Например, при проверке деловых писем" /></label>
        </div>
        <label>Инструкция<textarea bind:value={draft.body} required maxlength="8000" rows="8"
          placeholder="Исправляй опечатки и сохраняй авторский стиль."></textarea></label>
        {#if error}<p role="alert">{error}</p>{/if}
        <footer>
          {#if draft.id}<button type="button" class="button quiet danger" onclick={() => dialog.showModal()}>Удалить</button>{/if}
          <button class="button" type="button" onclick={() => skills.draft = undefined}>Отмена</button>
          <button class="button primary" type="submit">Сохранить</button>
        </footer>
      </form>
    {:else if skills.items.length}
      {#each skills.items as skill (skill.id)}
        <button class="collection-row" onclick={() => edit(skill)}>
          <Icon name="skills" size={20} />
          <span><strong>{skill.name}</strong><small>{skill.description || skill.body}</small></span>
          <Icon name="chevron" size={16} />
        </button>
      {/each}
    {:else}
      <p class="hint">Сохраните инструкцию для повторяющихся задач. В чате можно выбрать навык вручную или доверить выбор приложению.</p>
    {/if}
  </div>
</div>
<dialog bind:this={dialog}>
  <h2>Удалить навык «{draft?.name}»?</h2>
  <footer><button class="button" onclick={() => dialog.close()}>Отмена</button>
    <button class="button danger" onclick={remove}>Удалить навык</button></footer>
</dialog>
