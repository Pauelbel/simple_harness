<script lang="ts">
  import type { InstalledModule } from '../apps/src/extensions/module-settings'
  let { id, modules }: { id: string; modules: InstalledModule[] } = $props()
  const enabled = (name: string) => modules.some(item => item.installed && item.manifest.id === name)
</script>

{#if id === 'models'}
  {#await (__MSA_MODELS_CANDIDATE__ ? import('./models/Candidate.svelte') : import('./models/Preview.svelte')) then view}
    <view.default />
  {:catch}
    <p class="error-banner" role="alert">Не удалось открыть настройки моделей.</p>
  {/await}
{:else if id === 'chat-preview'}
  {#await import('./chat/Preview.svelte') then view}
    <view.default modelEnabled={enabled('models')} memoryEnabled={enabled('memory-preview')} />
  {:catch}
    <p class="error-banner" role="alert">Не удалось открыть чат.</p>
  {/await}
{:else if id === 'memory-preview'}
  {#await import('./memory/Preview.svelte') then view}
    <view.default />
  {:catch}
    <p class="error-banner" role="alert">Не удалось открыть настройки памяти.</p>
  {/await}
{/if}
