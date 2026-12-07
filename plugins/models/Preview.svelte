<script lang="ts">
  import ModelSettings from './ModelSettings.svelte'
  import { readDevModel, modelDevRequest, modelProfileKey } from './dev-model-client'
  let profile = $state(readDevModel())
  function save(next: typeof profile) {
    profile = next
    try { localStorage.setItem(modelProfileKey, JSON.stringify(next)) } catch { /* Keep the current session usable. */ }
  }
</script>

<div class="settings-content">
  <ModelSettings {profile} onChange={save}
    discover={(server) => modelDevRequest<string[]>('list', server)}
    probe={(server, model) => modelDevRequest<string>('probe', server, model)} />
</div>
