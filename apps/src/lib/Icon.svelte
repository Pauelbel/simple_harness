<script module lang="ts">
  const folder = 'M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z'
  const paths = {
    paperclip: 'M20 11.5 11 20.5a5.4 5.4 0 0 1-7.6-7.6l10-10a3.7 3.7 0 0 1 5.2 5.2l-10 10a2 2 0 0 1-2.8-2.8l9.1-9.1',
    note: 'M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8ZM14 2v6h6M8 13h8M8 17h6',
    chat: 'M20 11a7 7 0 0 1-7 7H8l-4 3v-5a7 7 0 0 1-1-4v-1a7 7 0 0 1 7-7h3a7 7 0 0 1 7 7ZM8 11h7',
    folder,
    'folder-plus': folder + 'M12 10v6m-3-3h6',
    chevron: 'm9 6 6 6-6 6',
    sun: 'M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0ZM12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.5 1.5M17.5 17.5 19 19M5 19l1.5-1.5M17.5 6.5 19 5',
    moon: 'M21 13A9 9 0 0 1 11 3a9 9 0 1 0 10 10Z',
    settings: 'M4 6h16M4 12h16M4 18h16M8 3v6M16 9v6M10 15v6',
    search: 'M17 10.5a6.5 6.5 0 1 1-13 0 6.5 6.5 0 1 1 13 0ZM16 16l5 5',
    plus: 'M12 5v14M5 12h14',
    close: 'm6 6 12 12M18 6 6 18',
    send: 'M12 19.5v-15m-6 6 6-6 6 6',
    stop: 'M6 5h12a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1Z',
    trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 10v6m4-6v6',
    pin: 'M16 9V4l1-1H7l1 1v5l-3 3v1h6v7l1 2 1-2v-7h6v-1z',
    skills: 'M13 2 4 14h7l-1 8 10-12h-8l1-8Z',
    memory: 'M9 4a3 3 0 0 0-5 3 4 4 0 0 0-1 7 4 4 0 0 0 5 5 2.5 2.5 0 0 0 4-2V6a3 3 0 0 0-3-3Zm6 0a3 3 0 0 1 5 3 4 4 0 0 1 1 7 4 4 0 0 1-5 5 2.5 2.5 0 0 1-4-2V6a3 3 0 0 1 3-3ZM7 9a4 4 0 0 1 5 4m5-4a4 4 0 0 0-5 4m-5 2 1 1m9-1-1 1',
    models: 'm12 3 9 5-9 5-9-5 9-5ZM3 12l9 5 9-5M3 16l9 5 9-5',
    temperature: 'M14 13.6V5a3 3 0 0 0-6 0v8.6a5 5 0 1 0 6 0ZM11 9v8m-1 0a1 1 0 1 0 2 0 1 1 0 1 0-2 0ZM17 5h3m-3 4h2',
    down: 'm6 9 6 6 6-6',
    assistant: 'M10 3c.8 6 2 7.2 8 8-6 .8-7.2 2-8 8-.8-6-2-7.2-8-8 6-.8 7.2-2 8-8ZM19 2v5m-2.5-2.5h5M19 16v5m-2.5-2.5h5',
    person: 'M16 8a4 4 0 1 1-8 0 4 4 0 0 1 8 0ZM4 21a8 7 0 0 1 16 0',
    edit: 'm15 5 4 4M4 20l4-1L21 6l-4-4L4 15l-1 5Z',
  }
  export type IconName = keyof typeof paths
</script>

<script lang="ts">
  let { name, size = 20 }: { name: IconName; size?: number } = $props()
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill={name === 'stop' ? 'currentColor' : 'none'}
  stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d={paths[name]} transform={name === 'pin' ? 'rotate(35 12 12)' : undefined}/>
</svg>
