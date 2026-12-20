<script lang="ts">
  import Icon from './Icon.svelte'

  let { title, path, disabled, status, onChoose }: {
    title: string
    path: string
    disabled: boolean
    status: string
    onChoose: () => void
  } = $props()

  const displayPath = $derived(path
    .replace(/^\\\\\?\\UNC\\/i, '\\\\')
    .replace(/^\\\\\?\\(?=[a-z]:\\)/i, ''))
</script>

<section class="settings-card" aria-label={title}>
  <h2>{title}</h2>
  <button type="button" class="folder-setting" {disabled} onclick={onChoose}>
    <Icon name="folder" size={18} />
    <span class="folder-label">
      <strong>Место хранения</strong>
      <span class="folder-path">{displayPath}</span>
    </span>
    <Icon name="chevron" size={16} />
  </button>
  <p>При смене папки файлы остаются на прежнем месте.</p>
  {#if status}<p role="status">{status}</p>{/if}
</section>

<style>
  p { color: var(--muted); font-size: 13px; line-height: 1.45; margin: 0; }
  .folder-label { display: grid; gap: 3px; }
  .folder-path { color: var(--muted); font-size: 12px; overflow-wrap: anywhere; }
</style>
