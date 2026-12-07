<script lang="ts">
  import { onMount } from 'svelte'
  import StorageSettingsCard from '../lib/StorageSettingsCard.svelte'
  import { getNotesRoot, pickNotesRoot } from '../lib/bridge'

  let { onChange, disabled, busy = $bindable(false) }: {
    onChange: (path: string) => Promise<void>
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
  <StorageSettingsCard title="Папка заметок" path={notesRoot} disabled={busy || disabled} {status} onChoose={chooseFolder} />
</div>
