<script lang="ts">
  import { tick } from 'svelte'
  import Icon from '../lib/WorkspaceIcon.svelte'
  import type { Answer } from '../lib/model'

  let { preview, onGrow }: { preview?: Answer; onGrow: () => void } = $props()
  let panel: HTMLDivElement

  // Follow new text unless the reader has scrolled back to an earlier section.
  $effect.pre(() => {
    if (!preview || !panel?.clientHeight) return
    if (panel.scrollHeight <= panel.clientHeight) onGrow()
    if (panel.scrollHeight - panel.scrollTop - panel.clientHeight < 32) {
      void tick().then(() => { if (panel) panel.scrollTop = panel.scrollHeight })
    }
  })

  function toggle(event: Event & { currentTarget: HTMLDetailsElement }) {
    if (!event.currentTarget.open) return
    panel.scrollTop = panel.scrollHeight
    event.currentTarget.scrollIntoView({block: 'nearest'})
  }
</script>

<details class="progress" ontoggle={toggle}>
  <summary class="author">
    <Icon name="assistant" size={17}/>
    <span role="status">Готовлю ответ…</span>
    <span class="chevron"><Icon name="down" size={14}/></span>
  </summary>
  <div class="stream" bind:this={panel} aria-live="off">
    {#if preview?.reasoning}
      <strong>Ход рассуждений</strong>
      <div>{preview.reasoning}</div>
    {/if}
    {#if preview?.content}
      <strong>Черновик ответа</strong>
      <div>{preview.content}</div>
    {:else if !preview?.reasoning}
      <div>Жду ответа модели…</div>
    {/if}
  </div>
</details>

<style>
  details.progress { margin: 0; }
  summary { list-style: none; min-height: 26px; border-radius: 4px; }
  summary:hover, summary:focus-visible { color: var(--text); }
  summary:focus-visible { outline: 1px solid var(--accent); outline-offset: 2px; }
  .chevron { display: flex; }
  details[open] .chevron { transform: rotate(180deg); }
  .stream {
    max-height: 32vh; overflow: auto; margin-top: 6px; padding: 10px 12px;
    background: var(--surface); border-radius: 8px; scrollbar-width: thin;
  }
  strong { display: block; margin-bottom: 3px; font-size: 12px; color: var(--text); font-weight: 550; }
  div + strong { margin-top: 10px; }
  .stream > div { white-space: pre-wrap; }
</style>
