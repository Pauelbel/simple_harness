<script lang="ts">
  import { onMount } from 'svelte'
  import { invoke } from '@tauri-apps/api/core'
  import type { Skill } from '../lib/skills.svelte'

  type Text = Omit<Skill, 'id'>
  type Version = Omit<Skill, 'body'>
  type View = { id: string; draft: Text }
  let { binding, botName }: { binding?: { botId: string; chatId: string }; botName?: string } = $props()
  let query = $state('')
  let versions = $state<Version[]>([])
  let view = $state<View>()
  let candidate = $state(false)
  let history = $state<{revision:string; previous:string[]}>()
  let target = $state('')
  let busy = $state(false)
  let message = $state('')

  async function act(action: () => Promise<void>) {
    if (busy) return
    busy = true
    message = ''
    try { await action() } catch (e) { message = String(e) }
    finally { busy = false }
  }
  async function search() {
    versions = await invoke<Version[]>('chat_latest_skill_versions', { query })
  }
  onMount(() => { void act(search) })
  async function open(version?: Version) {
    view = undefined
    history = undefined
    target = ''
    if (version) {
      const draft = await invoke<Text>('chat_open_skill_version', { id: version.id })
      view = { id: version.id, draft }
      if (binding) history = await invoke('chat_skill_history', {binding,current:version.id})
    } else {
      view = await invoke<View>('chat_open_skill_candidate', { binding })
    }
    candidate = !version
  }
  async function restore() {
    if (!binding || !view || !history || !target) return
    message = await invoke<string>('chat_restore_skill_version', {binding,current:view.id,target,revision:history.revision})
    view = undefined
    await search()
  }
  async function copyToDraft() {
    if (binding && view) message = await invoke<string>('chat_copy_skill_to_draft', {binding,id:view.id})
  }
  async function decide(publish: boolean) {
    if (!view || !candidate) return
    const checkpoint = view.id
    view = undefined
    message = await invoke<string>('chat_review_skill', { binding, checkpoint, publish })
    if (publish) await search()
  }
</script>

<div class="collection published">
  {#if binding}
    <button class="button" disabled={busy} onclick={() => act(() => open())}>Открыть черновик бота «{botName}»</button>
  {/if}
  {#if view}
    <form class="editor" onsubmit={e => e.preventDefault()} aria-label={candidate ? 'Проверка черновика' : 'Опубликованная версия'}>
      <h3>{view.draft.name}</h3>
      <small>Версия {view.id}</small>
      <p>{view.draft.description}</p>
      <label>Инструкция<textarea rows="8" readonly value={view.draft.body}></textarea></label>
      <footer>
        {#if candidate}
          <button class="button" disabled={busy} onclick={() => act(() => decide(false))}>Отклонить</button>
          <button class="button primary" disabled={busy} onclick={() => act(() => decide(true))}>Опубликовать локально</button>
        {:else}
          {#if history?.previous.length}
            <label>Предыдущая версия<select bind:value={target}>
              <option value="">Выберите ID</option>
              {#each history.previous as id}<option value={id}>{id}</option>{/each}
            </select></label>
            <button type="button" class="button" disabled={busy || !target} onclick={() => act(restore)}>Выбрать для новых задач</button>
          {/if}
          {#if binding}<button type="button" class="button" disabled={busy} onclick={() => act(copyToDraft)}>Скопировать в черновик бота</button>{/if}
          <button class="button" onclick={() => view = undefined}>Закрыть</button>
        {/if}
      </footer>
    </form>
  {/if}
  {#if message}<p role="status">{message}</p>{/if}
  <h2>Общий локальный каталог</h2>
  <form class="editor" onsubmit={e => { e.preventDefault(); void act(search) }}>
    <input aria-label="Поиск опубликованных навыков" maxlength="160" bind:value={query} />
    <button class="button" disabled={busy}>Найти</button>
  </form>
  {#each versions as version (version.id)}
    <button class="collection-row" disabled={busy} onclick={() => act(() => open(version))}>
      <span><strong>{version.name}</strong><small>{version.description}</small></span>
    </button>
  {/each}
</div>

<style>
  .published { margin-top: 24px; display: grid; gap: 12px; }
  .published h3, .published p { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
