<script lang="ts">
  import type { Skill, Skills } from '../lib/skills.svelte'
  import Icon from '../lib/WorkspaceIcon.svelte'
  import PublishedSkills from './PublishedSkills.svelte'
  import { invoke } from '@tauri-apps/api/core'
  import { onMount } from 'svelte'
  let { skills, createSkill, nativeCatalog, binding, botName }: { skills: Skills; createSkill: boolean; nativeCatalog: boolean; binding?: {botId:string; chatId:string}; botName?:string } = $props()
  onMount(() => { if (createSkill && !skills.error) edit() })
  let draft = $state<Skill>()
  let error = $state('')
  let dialog: HTMLDialogElement
  function edit(item?: Skill) {
    draft = item ? { ...item } : { id: '', name: '', description: '', body: '' }
    error = ''
  }
  function save() {
    if (!draft) return
    try { skills.save(draft); draft = undefined }
    catch (reason) { error = reason instanceof Error ? reason.message : String(reason) }
  }
  async function saveForBot() {
    if (!binding || !draft) return
    const {name, description, body} = draft
    try {
      await invoke('chat_save_skill_draft', {binding, draft:{name,description,body}})
      draft = undefined
    } catch (e) { error = String(e) }
  }
  function remove() {
    if (!draft) return
    try { skills.remove(draft.id); draft = undefined }
    catch { error = 'Не удалось удалить навык.' }
    dialog.close()
  }
</script>

<div class="settings-content">
  <div class="collection">
    <header>
      <h2>Мои навыки</h2>
      <button class="button primary" onclick={() => edit()} disabled={!!draft || !!skills.error}>
        <Icon name="plus" size={16} />Новый навык
      </button>
    </header>
    {#if skills.error}<p role="alert">{skills.error}</p>{/if}
    {#if draft}
      <form class="editor" onsubmit={event => { event.preventDefault(); save() }}>
        <label>Название<input maxlength="60" required bind:value={draft.name} placeholder="Редактор" /></label>
        <label>Когда применять<input maxlength="240" bind:value={draft.description} placeholder="Например, при проверке деловых писем" /></label>
        <label>Инструкция<textarea bind:value={draft.body} required maxlength="8000" rows="8"
          placeholder="Исправляй опечатки и сохраняй авторский стиль."></textarea></label>
        {#if error}<p role="alert">{error}</p>{/if}
        <footer>
          {#if draft.id}<button type="button" class="button quiet danger" onclick={() => dialog.showModal()}>Удалить</button>{/if}
          <button class="button" type="button" onclick={() => draft = undefined}>Отмена</button>
          {#if nativeCatalog && binding}<button class="button" type="button" onclick={saveForBot}>Сохранить черновик бота «{botName}»</button>{/if}
          <button class="button primary" type="submit">Сохранить</button>
        </footer>
      </form>
    {:else if skills.items.length}
      {#each skills.items as skill (skill.id)}
        <button class="collection-row" onclick={() => edit(skill)}>
          <Icon name="skills" size={20} />
          <span><strong>{skill.name}</strong><small>{skill.description}</small></span>
          <Icon name="chevron" size={16} />
        </button>
      {/each}
    {:else}
      <p class="hint">Сохраните инструкцию для повторяющихся задач. В чате можно выбрать навык вручную или доверить выбор приложению.</p>
    {/if}
  </div>
  {#if nativeCatalog && !draft}<PublishedSkills {binding} {botName}/>{/if}
</div>
<dialog bind:this={dialog}>
  <h2>Удалить навык «{draft?.name}»?</h2>
  <footer><button class="button" onclick={() => dialog.close()}>Отмена</button>
    <button class="button danger" onclick={remove}>Удалить навык</button></footer>
</dialog>
