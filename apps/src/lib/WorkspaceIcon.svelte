<script lang="ts">
  import Icon from './Icon.svelte'
  let {name, size = 20}: {name: string; size?: number} = $props()
  const icons: Record<string,string> = {
    book: 'M12 6v15M3 4h4a5 5 0 0 1 5 3 5 5 0 0 1 5-3h4v14h-4a5 5 0 0 0-5 3 5 5 0 0 0-5-3H3Z',
    skills: 'M13 2 4 14h7l-1 8 10-12h-8l1-8Z',
    memory: 'M9 4a3 3 0 0 0-5 3 4 4 0 0 0-1 7 4 4 0 0 0 5 5 2.5 2.5 0 0 0 4-2V6a3 3 0 0 0-3-3Zm6 0a3 3 0 0 1 5 3 4 4 0 0 1 1 7 4 4 0 0 1-5 5 2.5 2.5 0 0 1-4-2V6a3 3 0 0 1 3-3ZM7 9a4 4 0 0 1 5 4m5-4a4 4 0 0 0-5 4m-5 2 1 1m9-1-1 1',
    models: 'm12 3 9 5-9 5-9-5 9-5ZM3 12l9 5 9-5M3 16l9 5 9-5',
    temperature: 'M14 13.6V5a3 3 0 0 0-6 0v8.6a5 5 0 1 0 6 0ZM11 9v8m-1 0a1 1 0 1 0 2 0 1 1 0 1 0-2 0ZM17 5h3m-3 4h2',
    down: 'm6 9 6 6 6-6',
    assistant: 'M10 3c.8 6 2 7.2 8 8-6 .8-7.2 2-8 8-.8-6-2-7.2-8-8 6-.8 7.2-2 8-8ZM19 2v5m-2.5-2.5h5M19 16v5m-2.5-2.5h5',
    person: 'M16 8a4 4 0 1 1-8 0 4 4 0 0 1 8 0ZM4 21a8 7 0 0 1 16 0',
    edit: 'm15 5 4 4M4 20l4-1L21 6l-4-4L4 15l-1 5Z',
  }
</script>

{#if icons[name]}
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7"
    stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={icons[name]}/></svg>
{:else}
  <Icon {name} {size}/>
{/if}
