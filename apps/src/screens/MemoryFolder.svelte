<script lang="ts">
  import { invoke, isTauri } from '@tauri-apps/api/core'
  import { onMount } from 'svelte'
  import StorageSettingsCard from '../lib/StorageSettingsCard.svelte'
  import { getMemoryRoot, type MemoryRoot } from '../lib/memory.svelte'

  let { busy = $bindable(false), disabled, onChange }: {
    busy: boolean; disabled: boolean; onChange: () => Promise<void>
  } = $props()
  let folder = $state<MemoryRoot>()
  let status = $state('')
  const desktop = isTauri()
  onMount(async () => {
    try { folder = await getMemoryRoot() }
    catch (error) { status = String(error) }
  })

  async function choose(reset = false) {
    if (busy || disabled || !desktop) return
    busy = true
    status = ''
    try {
      const path = reset ? null : await invoke<string | null>('pick_memory_root')
      if (!reset && !path) return
      folder = await invoke<MemoryRoot>('set_memory_root', {path})
      await onChange()
      status = 'Папка подключена. Память перечитана.'
    } catch (error) {
      status = String(error)
    } finally { busy = false }
  }
</script>

<div class="settings-content">
  <div class="settings-stack collection">
    <StorageSettingsCard title="Папка памяти" path={folder?.path ?? ''} {status}
      disabled={!desktop || disabled || busy} onChoose={() => choose()} />
    <section class="settings-card">
      <h2>Записи в Markdown</h2>
      <p class="hint">Выберите папку для хранения памяти. Внутри неё приложение использует подпапку <code>.memory</code>. По умолчанию она находится в библиотеке заметок.</p>
      <p class="hint">Раздел «Обо мне» хранится в <code>USER.md</code>, «Договорённости» — в <code>MEMORY.md</code>. Разделяйте записи пустой строкой.</p>
      <p class="hint">Прежние записи сеансов остаются в <code>.memory/sessions</code>. Приложение не добавляет их в общую память автоматически.</p>
      {#if !desktop}
        <p class="hint">Подключение папки доступно в приложении для Windows.</p>
      {:else if folder?.custom}
        <div class="settings-actions">
          <button class="button" disabled={busy || disabled} onclick={() => choose(true)}>Использовать папку заметок</button>
        </div>
      {/if}
      {#if disabled}<p class="hint" role="status">Дождитесь завершения записи.</p>{/if}
    </section>
  </div>
</div>
