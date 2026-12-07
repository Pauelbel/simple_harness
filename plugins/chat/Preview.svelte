<script lang="ts">
  import ChatPreview from './ChatPreview.svelte'
  import { MemoryPlugin } from '../memory/index'
  import { modelDevRequest, readDevModel, type ModelMessage } from '../models/dev-model-client'

  let { modelEnabled, memoryEnabled }: { modelEnabled: boolean; memoryEnabled: boolean } = $props()
  const profile = readDevModel()
  const memoryPlugin = new MemoryPlugin(localStorage)
  $effect(() => {
    memoryPlugin.setEnabled(memoryEnabled)
    return () => memoryPlugin.setEnabled(false)
  })
  let model = $derived(modelEnabled && profile.server && profile.model
    ? ({ messages }: { messages: readonly ModelMessage[] }) => modelDevRequest<string>('reply', profile.server, profile.model, messages)
    : undefined)
  let memory = $derived(memoryEnabled && model ? {
    getContext: (prompt: string) => memoryPlugin.context(profile.server, prompt),
    observe: async ({ prompt }: { prompt: string }) => {
      await memoryPlugin.extract(profile.server, prompt, ({ instruction, userData, signal }) =>
        modelDevRequest<string>('reply', profile.server, profile.model,
          [{ role: 'system', content: instruction }, { role: 'user', content: userData }], signal))
    },
  } : undefined)
</script>

<div class="settings-content"><ChatPreview {model} {memory} /></div>
