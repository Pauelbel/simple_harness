<script lang="ts">
  import { onMount } from 'svelte'
  import StorageSettingsCard from '../lib/StorageSettingsCard.svelte'
  import { getNotesRoot, pickNotesRoot } from '../lib/bridge'

  let { onChange, showHidden, onShowHidden, hiddenFoldersError, disabled, busy = $bindable(false) }: {
    onChange: (path: string) => Promise<void>
    showHidden: boolean
    onShowHidden: (value: boolean) => void
    hiddenFoldersError: string
    disabled: boolean
    busy: boolean
  } = $props()

  let notesRoot = $state('')
  let status = $state('')

  onMount(async () => {
    try {
      notesRoot = await getNotesRoot()
    } catch (error) {
      status = String(error)
    }
  })

  async function chooseFolder() {
    if (disabled || busy) return
    busy = true
    status = ''
    try {
      const path = await pickNotesRoot()
      if (!path || path === notesRoot) return
      await onChange(path)
      notesRoot = path
    } catch (error) {
      status = String(error)
    } finally {
      busy = false
    }
  }
</script>

<div class="settings-content">
  <div class="settings-stack">
    <StorageSettingsCard title="Папка заметок" path={notesRoot} disabled={busy || disabled} {status} onChoose={chooseFolder} />
    <section class="settings-card" aria-label="Дерево папок">
      <label class="settings-check">
        <input type="checkbox" checked={showHidden} disabled={busy || disabled} aria-describedby="hidden-folders-help"
          onchange={event => onShowHidden(event.currentTarget.checked)} />
        Показывать скрытые папки
      </label>
      <p class="hint" id="hidden-folders-help">В дереве появятся .memory, .git и другие скрытые папки. Файлы в них доступны только для чтения.</p>
      {#if hiddenFoldersError}<p role="alert">{hiddenFoldersError}</p>{/if}
    </section>
  </div>
</div>
