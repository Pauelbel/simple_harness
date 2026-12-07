<script lang="ts">
  import ModelSettings from './ModelSettings.svelte'
  import { listModels, testReply, modelProfileKey } from './native-models'
  type Profile = { server: string; model: string }

  function read(): Profile {
    try {
      const prior = JSON.parse(localStorage.getItem(modelProfileKey) ?? 'null')
      if (typeof prior?.server === 'string' && typeof prior?.model === 'string') return { server: prior.server, model: prior.model }
    } catch { /* Missing profile. */ }
    return { server: '', model: '' }
  }
  let profile = $state(read())
  let saveError = $state(false)
  function save(next: Profile) {
    profile = next
    try { localStorage.setItem(modelProfileKey, JSON.stringify(next)); saveError = false }
    catch { saveError = true }
  }
</script>

<div class="settings-content">
  <ModelSettings {profile} onChange={save} discover={listModels} probe={testReply} />
  {#if saveError}<p class="error-banner" role="alert">Настройки не сохранились. Проверьте доступ к хранилищу приложения.</p>{/if}
</div>
