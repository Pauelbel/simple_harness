<script lang="ts">
  import Icon from '../lib/Icon.svelte'
  import { imageTypes } from '../../../plugins/chat/chat-images'

  let { disabled, onFiles }: { disabled: boolean; onFiles: (files: File[]) => void } = $props()
  const menuId = $props.id()
  let anchor: HTMLButtonElement
  let menu: HTMLDivElement
  let input: HTMLInputElement

  function place(event: ToggleEvent) {
    if (event.newState !== 'open') return
    const rect = anchor.getBoundingClientRect()
    menu.style.left = Math.max(6, Math.min(rect.left, window.innerWidth - 206)) + 'px'
    menu.style.bottom = rect.top >= 92 ? (window.innerHeight - rect.top + 6) + 'px' : 'auto'
    menu.style.top = rect.top >= 92 ? 'auto' : rect.bottom + 6 + 'px'
  }
</script>

<svelte:window onresize={() => menu?.hidePopover()} onblur={() => menu?.hidePopover()} />
<button type="button" class="composer-trigger" bind:this={anchor} popovertarget={menuId} {disabled}
  title="Добавить вложение" aria-label="Добавить вложение"><Icon name="paperclip" size={18} /></button>
<div id={menuId} bind:this={menu} popover="auto" onbeforetoggle={place} class="attachment-menu">
  <button type="button" onclick={() => { menu.hidePopover(); input.click() }}>
    <Icon name="paperclip" size={16} />Прикрепить изображение
  </button>
  <small>PNG, JPEG или WebP</small>
</div>
<input type="file" multiple accept={imageTypes} bind:this={input} hidden onchange={() => {
  onFiles(Array.from(input.files ?? []))
  input.value = ''
}} />

<style>
  .composer-trigger { display: grid; place-items: center; flex: none; width: 32px; height: 32px; padding: 0; border: 0; border-radius: 6px; color: var(--text); background: transparent; cursor: pointer; }
  .composer-trigger:hover:enabled, .attachment-menu button:hover { background: var(--hover); }
  .composer-trigger:disabled { color: var(--muted); opacity: .5; }
  .attachment-menu { min-width: 198px; position: fixed; inset: auto; margin: 0; padding: 4px; border: 1px solid var(--border); border-radius: 9px; background: var(--surface); color: var(--text); box-shadow: var(--popover-shadow); }
  .attachment-menu small { display:block; padding:0 10px 6px; color:var(--muted); font-size:var(--caption-size); }
  .attachment-menu button { display: flex; align-items: center; gap: 8px; padding: 7px 10px; border: 0; border-radius: 6px; background: transparent; color: inherit; font: inherit; font-size: 13px; cursor: pointer; }
</style>
