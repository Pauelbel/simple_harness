<script lang="ts">
  import type { createExtensions } from '../extensions/manager.svelte'
  let { extensions }: { extensions: ReturnType<typeof createExtensions> } = $props()
  let error = $state('')
  let busy = $state(false)
  let input: HTMLInputElement
  async function change(action: () => Promise<void>) {
    busy = true
    error = ''
    try { await action() }
    catch (reason) { error = reason instanceof Error ? reason.message : String(reason) }
    finally { busy = false }
  }
  function install() {
    const file = input.files?.[0]
    input.value = ''
    if (!file || busy) return
    void change(async () => {
      if (file.size > 3 * 1024 * 1024) throw Error('Файл превышает 3 МБ.')
      await extensions.installFile!(await file.text())
    })
  }
</script>

<section class="settings-card extras">
  <header>
    <h2>Расширения</h2>
    <input type="file" hidden accept="application/json,.json" bind:this={input} onchange={install}/>
    <button class="button" disabled={busy || extensions.checking} onclick={() => input.click()}>Подключить из файла</button>
  </header>
  {#each extensions.modules as item (item.manifest.id)}
    <label>{item.manifest.label}
      <input type="checkbox" role="switch" checked={item.installed} disabled={busy}
        onchange={() => change(() => extensions.enable(item.manifest.id, !item.installed))}/>
    </label>
  {/each}
  {#if error || extensions.status}<p role="alert">{error || extensions.status}</p>{/if}
</section>

<style>
  .extras { margin-top: 16px; }
  label, header { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  h2 { margin: 0; font-size: 16px; }
</style>
