<script lang="ts">
  import { tick } from 'svelte'
  import type { Entry } from './library-preferences.svelte'

  let { disabled, beginRename, toggleEntryPin, askToDeleteEntry, isEntryPinned }: {
    disabled: boolean
    beginRename: (entry: Entry, title: string) => void
    toggleEntryPin: (entry: Entry) => void
    askToDeleteEntry: (entry: Entry) => void
    isEntryPinned: (entry: Entry) => boolean
  } = $props()

  let context = $state<(Entry & { title: string; x: number; y: number; anchor: HTMLElement }) | null>(null)
  let menuEl: HTMLDivElement | undefined = $state()

  export async function openEntryMenu(event: MouseEvent | KeyboardEvent, entry: Entry, title: string) {
    if (disabled) return
    event.preventDefault()
    const anchor = event.currentTarget as HTMLElement
    const box = anchor.getBoundingClientRect()
    const x = event instanceof MouseEvent && event.clientX ? event.clientX : box.left
    const y = event instanceof MouseEvent && event.clientY ? event.clientY : box.bottom
    context = { ...entry, title, x: Math.max(4, Math.min(x, innerWidth - 156)), y: Math.max(4, Math.min(y, innerHeight - 104)), anchor }
    await tick()
    menuEl?.querySelector('button')?.focus()
  }

  export function dismissEntryMenu(restore = false) {
    const anchor = context?.anchor
    context = null
    if (restore) anchor?.focus()
  }

  export function entryKey(event: KeyboardEvent, entry: Entry, title: string) {
    if (event.key === 'F2') {
      event.preventDefault()
      beginRename(entry, title)
    } else if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) {
      void openEntryMenu(event, entry, title)
    }
  }

  function menuKey(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault()
      dismissEntryMenu(true)
    } else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
      event.preventDefault()
      const buttons = Array.from(menuEl?.querySelectorAll('button') ?? [])
      const current = buttons.findIndex(button => button === document.activeElement)
      const next = event.key === 'Home' ? 0 : event.key === 'End' ? buttons.length - 1
        : (current + (event.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length
      buttons[next]?.focus()
    } else if (event.key === 'Tab') {
      dismissEntryMenu(true)
    }
  }
</script>

<svelte:window onclick={(event) => { if (context && !menuEl?.contains(event.target as Node)) dismissEntryMenu() }} />

{#if context}
  <div class="entry-context" role="menu" aria-label="Действия с записью" tabindex="-1" bind:this={menuEl}
    style:left={context.x + 'px'} style:top={context.y + 'px'} onkeydown={menuKey}>
    <button type="button" class="button quiet" role="menuitem" onclick={() => {
      if (context) { const entry = context; dismissEntryMenu(); beginRename(entry, entry.title) }
    }}>Редактировать</button>
    <button type="button" class="button quiet" role="menuitem" onclick={() => {
      if (context) { const entry = context; dismissEntryMenu(true); toggleEntryPin(entry) }
    }}>{isEntryPinned(context) ? 'Открепить' : 'Закрепить'}</button>
    <button type="button" class="button quiet danger" role="menuitem" onclick={() => {
      if (context) { const entry = context; dismissEntryMenu(true); askToDeleteEntry(entry) }
    }}>Удалить</button>
  </div>
{/if}
