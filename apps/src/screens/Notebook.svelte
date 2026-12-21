<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import Icon from '../lib/Icon.svelte'
  import NotebookNameInput from '../lib/NotebookNameInput.svelte'
  import DeleteDialog from '../lib/DeleteDialog.svelte'
  import PanelDivider from '../lib/PanelDivider.svelte'
  import MarkdownEditor from '../lib/MarkdownEditor.svelte'
  import {
    createFolder, createNote, deleteNote, getNotesRoot, listLibrary, readNote, setNotesRoot,
    moveFolder, relocatePath, renameFolder, renameNote, trashFolder, type NoteSummary,
  } from '../lib/bridge'

  import EntryMenu from './EntryMenu.svelte'
  import { createNoteDraft } from './note-draft.svelte'
  import { createLibraryPreferences, type Entry } from './library-preferences.svelte'
  import { folderDrag } from './folder-drag.svelte'
  import { createHiddenFolders } from './hidden-folders.svelte'

  let { active, updating, showHidden }: { active: boolean; updating: boolean; showHidden: boolean } = $props()
  const hidden = createHiddenFolders()
  const prefs = createLibraryPreferences()
  const drag = folderDrag(() => navigating || updating, moveInTree)
  const { load: loadPinnedNotes, savePinnedNotes, savePinnedFolders, isEntryPinned, toggleEntryPin } = prefs
  let pinnedNotes = $derived(prefs.pinnedNotes)
  let pinnedFolders = $derived(prefs.pinnedFolders)
  let folderOrder = $derived(prefs.order)
  let noteFolderWidth = $state(176)
  let noteListWidth = $state(200)
  let layoutWidth = $state(0)
  // Keep at least 43% of the notebook for the document as the window or zoom changes.
  const folderLimit = $derived(layoutWidth ? Math.max(134, Math.min(300, Math.floor(layoutWidth * .27))) : 300)
  const listLimit = $derived(layoutWidth ? Math.max(176, Math.min(330, Math.floor(layoutWidth * .30))) : 330)
  const folderSize = $derived(Math.min(noteFolderWidth, folderLimit))
  const listSize = $derived(Math.min(noteListWidth, listLimit))
  let query = $state('')
  let searchOpen = $state(false)
  let searchInput: HTMLInputElement | undefined = $state()
  let searchButton: HTMLButtonElement | undefined = $state()
  let folders: string[] = $state([])
  let selectedFolder = $state('')
  let expandedFolders = $state(new Set<string>())
  let notes: NoteSummary[] = $state([])
  let activePath = $state('')
  let editorRevision = $state(0)
  let editor: ReturnType<typeof MarkdownEditor> | undefined = $state()
  let editorWasFocused = false
  let openingNote = $state(false)
  const draft = createNoteDraft(() => editor?.readMarkdown(), message => {
    if (message) reportFailure(message)
    else errorMessage = ''
  }, summary => {
    const index = notes.findIndex(note => note.path === summary.path)
    if (index >= 0) notes[index] = summary
  })
  const saving = $derived(draft.saving)
  let noteFontSize = $state(16)
  let loading = $state(false)
  let initialized = false
  let refreshNeeded = $state(false)
  let refreshTask = $state.raw<Promise<void>>()
  let errorMessage = $state('')
  let creating = $state<'folder' | 'note' | null>(null)
  let createBusy = $state(false)
  let deletingNote = $state(false)
  let noteDeleteDialog = $state<ReturnType<typeof DeleteDialog>>()
  let pendingDelete = $state<Entry>()
  let editing = $state<(Entry & { title: string }) | null>(null)
  let menu = $state<EntryMenu>()
  const browsingFiles = $derived(showHidden && hidden.tree.has(selectedFolder))
  const searchLabel = $derived(browsingFiles ? 'Поиск файлов' : 'Поиск заметок')
  let folderNotes = $derived(browsingFiles
    ? (hidden.tree.get(selectedFolder)?.files ?? []).map(path => ({ path, title: fileName(path), excerpt: '' }))
    : selectedFolder ? notes.filter((note) => parentPath(note.path) === selectedFolder) : notes)
  let searchTerm = $derived(query.trim().toLocaleLowerCase('ru'))
  let filteredNotes = $derived(folderNotes.filter((note) =>
    `${note.title} ${note.excerpt}`.toLocaleLowerCase('ru').includes(searchTerm),
  ).sort((left, right) => Number(pinnedNotes.has(right.path)) - Number(pinnedNotes.has(left.path))))
  let activeNote = $derived(notes.find((note) => note.path === activePath) ??
    (activePath ? { path: activePath, title: 'Черновик', excerpt: '' } : undefined))
  let navigating = $derived(loading || openingNote || saving || createBusy || deletingNote || !!refreshTask)

  function reportFailure(error: unknown) {
    errorMessage = error instanceof Error ? error.message : String(error)
    refreshNeeded = true
  }

  async function refreshLibrary() {
    loading = !initialized
    try {
      const [library, root] = await Promise.all([listLibrary(showHidden), initialized ? '' : getNotesRoot().catch(() => '')])
      if (root) loadPinnedNotes(root)
      const first = !initialized
      initialized = true
      folders = library.folders
      notes = library.notes
      const failure = await hidden.refresh(showHidden ? library.hiddenFolders ?? [] : [], expandedFolders, selectedFolder)
      if (failure) errorMessage = String(failure)
      const available = new Set([...folders, ...hidden.tree.keys()])
      while (selectedFolder && !available.has(selectedFolder)) selectedFolder = parentPath(selectedFolder)
      expandedFolders = new Set([...expandedFolders].filter(path => available.has(path)))
      if (first && notes[0]) {
        const path = notes[0].path
        draft.load(await readNote(path))
        activePath = path
      } else if (activePath) {
        const exists = notes.some(note => note.path === activePath)
        const disk = exists ? await readNote(activePath) : undefined
        if (draft.reconcile(disk)) {
          editorRevision++
          if (!exists) activePath = ''
        }
        if (draft.conflict) errorMessage = ''
      }
    } catch (error) {
      errorMessage = error instanceof Error ? error.message : String(error)
    } finally {
      loading = false
    }
  }

  $effect(() => {
    if (!active) return
    refreshNeeded = true
    if (editorWasFocused) untrack(() => editor?.focus())
  })

  $effect(() => {
    if (showHidden || refreshTask) return
    untrack(() => {
      if (hidden.tree.has(selectedFolder)) {
        showFolder('')
        errorMessage = ''
      }
      if (hidden.tree.size) {
        expandedFolders = new Set([...expandedFolders].filter(path => !hidden.tree.has(path)))
        hidden.clear()
      }
    })
  })

  // Coalesce focus changes during saves or navigation. A scan must never
  // replace a newer tree while another file operation is in progress.
  $effect(() => {
    if (!active || !refreshNeeded || navigating || updating) return
    refreshNeeded = false
    refreshTask = untrack(refreshLibrary).finally(() => { refreshTask = undefined })
  })

  $effect(() => {
    if (!activePath || !draft.needsAutosave || navigating || updating) return
    const timer = setTimeout(() => { void persist() }, 650)
    return () => clearTimeout(timer)
  })

  let orderedFolders = $derived.by(() => {
    const rank = new Map(folderOrder.map((path, index) => [path, index]))
    return [...folders].sort((a, b) =>
      (rank.get(a) ?? Infinity) - (rank.get(b) ?? Infinity) || a.localeCompare(b, 'ru', { numeric: true }))
  })

  let visibleFolders = $derived.by(() => {
    const children = new Map<string, string[]>()
    const paths = showHidden ? [...orderedFolders, ...hidden.tree.keys()] : orderedFolders
    for (const path of paths) {
      const parent = parentPath(path)
      const siblings = children.get(parent)
      if (siblings) siblings.push(path)
      else children.set(parent, [path])
    }
    const rows: { path: string; depth: number; hasChildren: boolean }[] = []
    function append(parent: string, depth: number) {
      const siblings = children.get(parent) ?? []
      for (const path of [...siblings].sort((a, b) => Number(pinnedFolders.has(b)) - Number(pinnedFolders.has(a)))) {
        const unloaded = hidden.tree.has(path) && !hidden.tree.get(path)
        rows.push({ path, depth, hasChildren: children.has(path) || unloaded })
        if (expandedFolders.has(path)) append(path, depth + 1)
      }
    }
    append('', 0)
    return rows
  })

  function parentPath(path: string) {
    return path.slice(0, Math.max(0, path.lastIndexOf('/')))
  }

  function fileName(path: string) {
    return path.slice(path.lastIndexOf('/') + 1)
  }

  async function toggleSearch() {
    searchOpen = !searchOpen
    if (!searchOpen) query = ''
    await tick()
    if (searchOpen) searchInput?.focus()
    else searchButton?.focus()
  }

  function changeNoteFontSize(increase: boolean) {
    noteFontSize = Math.min(32, Math.max(10, noteFontSize + (increase ? 2 : -2)))
  }

  export function status() {
    return { activeNote, openingNote, saving, createBusy, deletingNote, dirty: draft.dirty }
  }

  export function leave() {
    draft.captureDraft()
    menu?.dismissEntryMenu()
    drag.clear()
  }

  async function moveInTree(source: string, drop: { target: string; position: 'before' | 'inside' | 'after' }) {
    const parent = drop.position === 'inside' ? drop.target : parentPath(drop.target)
    openingNote = true
    try {
      const previousOrder = orderedFolders
      let destination = source
      if (parent !== parentPath(source)) {
        if (!(await persist())) return
        destination = await moveFolder(source, parent)
      }
      const relocate = (path: string) => relocatePath(path, source, destination)
      const order = previousOrder.filter((path) => path !== source).map(relocate)
      const targetIndex = order.indexOf(drop.target)
      const insertAt = drop.position === 'inside' ? order.length : targetIndex + Number(drop.position === 'after')
      order.splice(insertAt, 0, destination)
      errorMessage = ''
      if (destination !== source) {
        if (showHidden) refreshNeeded = true
        folders = folders.map(relocate)
        notes = notes.map((note) => ({ ...note, path: relocate(note.path) }))
        activePath = relocate(activePath)
        selectedFolder = relocate(selectedFolder)
        expandedFolders = new Set([...expandedFolders].map(relocate))
        if (pinnedNotes.size) savePinnedNotes(new Set([...pinnedNotes].map(relocate)))
        if (pinnedFolders.size) savePinnedFolders(new Set([...pinnedFolders].map(relocate)))
      }
      if (parent) expandedFolders = new Set([...expandedFolders, parent])
      if (!prefs.saveOrder(order)) errorMessage = 'Папка обновлена, но не удалось сохранить порядок.'
    } catch (error) {
      reportFailure(error)
    } finally {
      openingNote = false
    }
  }

  export async function updateNotesFolder(path: string) {
    if (refreshTask) await refreshTask
    if (navigating) throw new Error('Дождитесь окончания работы с заметкой.')
    if (!(await persist())) throw new Error('Сохраните открытую заметку перед сменой папки.')
    await setNotesRoot(path)
    initialized = true
    loadPinnedNotes(path)
    activePath = ''
    draft.load('')
    folders = []
    hidden.clear()
    notes = []
    selectedFolder = ''
    expandedFolders = new Set()
    creating = null
    query = ''
    try {
      const library = await listLibrary(showHidden)
      await hidden.refresh(library.hiddenFolders ?? [], expandedFolders, selectedFolder)
      folders = library.folders
      notes = library.notes
      errorMessage = ''
    } catch {
      errorMessage = 'Папка сохранена, но прочитать заметки пока не удалось.'
    }
  }

  async function openNote(path: string) {
    if (openingNote || saving || path === activePath) return
    openingNote = true
    try {
      errorMessage = ''
      if (browsingFiles) {
        await hidden.openFile(path)
        return
      }
      const content = await readNote(path)
      if (!(await persist())) return
      activePath = path
      draft.load(content)
    } catch (error) {
      reportFailure(error)
    } finally {
      openingNote = false
      loading = false
    }
  }

  async function persist() {
    if (refreshTask) await refreshTask
    if (deletingNote) return false
    return draft.persist(activePath)
  }

  async function saveCopy() {
    if (navigating || updating || !draft.conflict) return
    createBusy = true
    try {
      draft.captureDraft()
      const content = draft.content
      const title = 'Черновик ' + new Date().toISOString().slice(0, 19).replace('T', ' ').replaceAll(':', '-')
      const copy = await createNote(title, '', content)
      draft.markSaved(content)
      activePath = copy.path
      selectedFolder = ''
      query = ''
      notes = [copy, ...notes]
      errorMessage = ''
    } catch (error) {
      errorMessage = error instanceof Error ? error.message : String(error)
    } finally {
      createBusy = false
    }
  }

  export async function persistLatest() {
    if (draft.pendingSave) await draft.pendingSave
    return persist()
  }

  function beginRename(entry: Entry, title: string) {
    if (navigating || updating) return
    menu?.dismissEntryMenu()
    creating = null
    editing = { ...entry, title }
  }

  async function commitRename(title: string) {
    const entry = editing
    if (!entry || navigating || updating) return
    if (title === entry.title) { editing = null; return }
    createBusy = true
    try {
      if (!(await persistLatest())) return
      if (entry.kind === 'folder') {
        const to = await renameFolder(entry.path, title)
        if (showHidden) refreshNeeded = true
        const relocate = (path: string) => relocatePath(path, entry.path, to)
        folders = folders.map(relocate)
        notes = notes.map(note => ({ ...note, path: relocate(note.path) }))
        selectedFolder = relocate(selectedFolder)
        activePath = relocate(activePath)
        expandedFolders = new Set([...expandedFolders].map(relocate))
        prefs.saveOrder(folderOrder.map(relocate))
        savePinnedNotes(new Set([...pinnedNotes].map(relocate)))
        if (pinnedFolders.size) savePinnedFolders(new Set([...pinnedFolders].map(relocate)))
      } else {
        const [note, content] = await renameNote(entry.path, title)
        notes = notes.map(old => old.path === entry.path ? note : old)
        if (pinnedNotes.has(entry.path)) {
          const next = new Set(pinnedNotes)
          next.delete(entry.path)
          next.add(note.path)
          savePinnedNotes(next)
        }
        if (activePath === entry.path) {
          draft.load(content)
          if (activePath === note.path) editorRevision++
          activePath = note.path
        }
      }
      errorMessage = ''
      editing = null
    } catch (error) {
      reportFailure(error)
    } finally { createBusy = false }
  }

  function askToDeleteEntry(entry: Entry) {
    pendingDelete = entry
    const message = entry.kind === 'folder'
      ? 'Папка «' + entry.path + '» со всем содержимым будет перемещена в .trash внутри папки заметок.'
      : 'Файл «' + entry.path + '» будет удалён с диска без возможности восстановления в приложении.'
    void noteDeleteDialog?.open(message)
  }

  async function deleteSelectedEntry() {
    const target = pendingDelete
    if (!target) return
    const { path, kind } = target
    if (refreshTask) await refreshTask
    if (loading || openingNote || createBusy || deletingNote || updating) {
      throw new Error('Дождитесь окончания текущей операции с заметками.')
    }
    const matches = (entry: string) => entry === path || kind === 'folder' && entry.startsWith(path + '/')
    if (kind === 'folder' ? !folders.includes(path) : !notes.some(note => note.path === path)) return
    if (matches(activePath) && !(await persistLatest())) {
      throw new Error('Сначала сохраните изменения в открытой заметке. Удаление отменено.')
    }
    deletingNote = true
    try {
      if (draft.pendingSave) await draft.pendingSave
      if (kind === 'folder') {
        await trashFolder(path)
        if (showHidden) refreshNeeded = true
        folders = folders.filter(folder => !matches(folder))
        expandedFolders = new Set([...expandedFolders].filter(folder => !matches(folder)))
        prefs.saveOrder(folderOrder.filter(folder => !matches(folder)))
        savePinnedFolders(new Set([...pinnedFolders].filter(folder => !matches(folder))))
        if (matches(selectedFolder)) showFolder(parentPath(path))
      } else await deleteNote(path)
      if (matches(activePath)) {
        activePath = ''
        draft.load('')
      }
      savePinnedNotes(new Set([...pinnedNotes].filter(pin => !matches(pin))))
      notes = notes.filter(note => !matches(note.path))
      errorMessage = ''
    } catch (error) {
      refreshNeeded = true
      throw error
    } finally {
      deletingNote = false
    }
  }
  function toggleFolder(path: string) {
    const next = new Set(expandedFolders)
    if (!next.delete(path)) next.add(path)
    expandedFolders = next
  }

  async function expandOrCollapse(path: string) {
    if (navigating || updating) return
    if (!expandedFolders.has(path) && hidden.tree.has(path)) {
      openingNote = true
      try {
        await hidden.expand(path)
        errorMessage = ''
      } catch (error) {
        errorMessage = String(error)
        return
      } finally { openingNote = false }
    }
    toggleFolder(path)
  }

  function showFolder(path: string) {
    if (path && !expandedFolders.has(path)) toggleFolder(path)
    if (path === selectedFolder) return
    hidden.closeFile()
    editing = null
    selectedFolder = path
    query = ''
    creating = null
    activePath = ''
    draft.load('')
  }

  async function selectFolder(path: string) {
    if (navigating || updating) return
    if (path === selectedFolder && !browsingFiles) {
      showFolder(path)
      return
    }
    openingNote = true
    try {
      if (await persist()) {
        if (hidden.tree.has(path)) await hidden.expand(path)
        errorMessage = ''
        showFolder(path)
      }
    } catch (error) {
      errorMessage = String(error)
    } finally {
      openingNote = false
    }
  }

  async function addFolder(title: string) {
    if (!title || navigating || updating) return
    createBusy = true
    try {
      errorMessage = ''
      const parent = selectedFolder
      const path = await createFolder(title, parent)
      folders = [...folders, path]
      if (parent && !expandedFolders.has(parent)) toggleFolder(parent)
      creating = null
      if (await persist()) showFolder(path)
    } catch (error) {
      reportFailure(error)
    } finally {
      createBusy = false
    }
  }

  async function addNote(title: string) {
    if (!title || navigating || updating) return
    createBusy = true
    try {
      if (!(await persist())) return
      const note = await createNote(title, selectedFolder)
      notes = [note, ...notes]
      creating = null
      query = ''
      await openNote(note.path)
    } catch (error) {
      reportFailure(error)
    } finally {
      createBusy = false
    }
  }

  onMount(() => {
    const shortcut = (event: KeyboardEvent) => {
      if (!active || !event.ctrlKey || event.altKey || event.metaKey || event.isComposing) return
      if (event.key.toLowerCase() === 's' || event.code === 'KeyS') {
        event.preventDefault()
        if (!updating) void persistLatest()
        return
      }
    }
    window.addEventListener('keydown', shortcut, true)
    return () => {
      window.removeEventListener('keydown', shortcut, true)
    }
  })
</script>

<svelte:window onpointermove={drag.move} onpointerup={drag.finish}
  onpointercancel={drag.clear} onblur={drag.clear} onfocus={() => { if (active) refreshNeeded = true }} />

{#if active || activePath}
  <div class="notes-layout" bind:clientWidth={layoutWidth} hidden={!active} inert={!active || updating}
    onfocusin={event => { editorWasFocused = event.target instanceof HTMLElement && event.target.isContentEditable }}
    style:--note-folder-width={`${folderSize}px`} style:--note-list-width={`${listSize}px`}>
    <section class="folder-panel" aria-label="Папки">
      <div class="panel-heading">
        <strong>Папки</strong>
        <button class="accent-button" title={browsingFiles ? 'Только чтение' : 'Новая папка'} aria-label="Новая папка" disabled={navigating || browsingFiles} aria-expanded={creating === 'folder'} onclick={() => creating = creating === 'folder' ? null : 'folder'}><Icon name="folder-plus" size={18} /></button>
      </div>
      <div class="folder-list">
        <button class="folder-root" class:active={!selectedFolder} class:drop-inside={drag.drop?.target === ''}
          title="Все заметки. Перетащите сюда папку, чтобы переместить её в корень."
          aria-current={!selectedFolder ? 'true' : undefined} disabled={navigating} onclick={() => selectFolder('')}
          data-folder-drop="">
          <Icon name="note" size={17} /><span>Все заметки</span>
        </button>
        {#if creating === 'folder'}
          <NotebookNameInput label="Имя папки" disabled={navigating} onCommit={addFolder} onCancel={() => creating = null} />            {/if}
        {#each visibleFolders as { path, depth, hasChildren } (path)}
          {@const title = fileName(path)}
          {@const readOnly = hidden.tree.has(path)}
          <div class="folder-row" class:active={selectedFolder === path} class:dragging-folder={path === drag.source}
            class:drop-before={drag.drop?.target === path && drag.drop.position === 'before'}
            class:drop-inside={drag.drop?.target === path && drag.drop.position === 'inside'}
            class:drop-after={drag.drop?.target === path && drag.drop.position === 'after'}
            style:--depth={depth} data-folder-drop={readOnly ? undefined : path}>
            {#if hasChildren}
              {@const toggleLabel = expandedFolders.has(path) ? `Свернуть ${title}` : `Развернуть ${title}`}
              <button class="folder-toggle" aria-expanded={expandedFolders.has(path)} title={toggleLabel} aria-label={toggleLabel} onclick={() => expandOrCollapse(path)}>
                <Icon name="chevron" size={13} />
              </button>
            {:else}
              <span class="folder-toggle-spacer"></span>
            {/if}
            {#if readOnly}
              <button class="folder-select" title={path + ' · Только чтение'} aria-current={selectedFolder === path ? 'true' : undefined}
                disabled={navigating} onclick={() => selectFolder(path)}>
                <Icon name="folder" size={15} /><span class="entry-label">{title}</span>
              </button>
            {:else if editing?.kind === 'folder' && editing.path === path}
              <NotebookNameInput label="Новое имя папки" initial={editing.title} disabled={navigating} onCommit={commitRename} onCancel={() => editing = null} />
            {:else}
              <button class="folder-select" title={path} aria-current={selectedFolder === path ? 'true' : undefined}
                disabled={navigating} onpointerdown={(event) => drag.start(event, path)}
                oncontextmenu={(event) => menu?.openEntryMenu(event, { kind: 'folder', path }, title ?? path)}
                onkeydown={(event) => menu?.entryKey(event, { kind: 'folder', path }, title ?? path)}
                ondblclick={() => beginRename({ kind: 'folder', path }, title ?? path)}
                onclick={(event) => { if (!drag.suppressClick || event.detail === 0) void selectFolder(path) }}>
                <Icon name="folder" size={15} /><span class="entry-label">{title}</span>
                {#if pinnedFolders.has(path)}<span class="pin-indicator" title="Закреплено" aria-hidden="true"><Icon name="pin" size={13} /></span>{/if}
              </button>
            {/if}              </div>
        {/each}
      </div>
      <PanelDivider bind:width={() => folderSize, value => noteFolderWidth = value}
        storageKey="my-simple-ai-note-folder-width" label="Ширина панели папок" minWidth={134} maxWidth={folderLimit} />
    </section>
    <section class="library-panel" aria-label="Заметки">
      <div class="panel-heading">
        <div><strong>{browsingFiles ? 'Файлы' : 'Заметки'}</strong><span>{folderNotes.length}</span></div>
        <div>
          <button class="accent-button" title={searchOpen ? 'Закрыть ' + searchLabel.toLowerCase() : searchLabel}
            aria-label={searchOpen ? 'Закрыть ' + searchLabel.toLowerCase() : searchLabel} aria-expanded={searchOpen}
            bind:this={searchButton} onclick={toggleSearch}><Icon name="search" size={15} /></button>
          <button class="accent-button" title={browsingFiles ? 'Только чтение' : 'Новая заметка'} aria-label="Новая заметка" disabled={navigating || browsingFiles} aria-expanded={creating === 'note'} onclick={() => creating = creating === 'note' ? null : 'note'}><Icon name="plus" size={16} /></button>
        </div>
      </div>
      {#if searchOpen}
        <div class="search">
          <input class="notebook-input" bind:this={searchInput} bind:value={query} aria-label={searchLabel} title={searchLabel} placeholder={searchLabel} onkeydown={(event) => { if (event.key === 'Escape') void toggleSearch() }} />
        </div>
      {/if}
      <div class="note-list">
        {#if creating === 'note'}
          <NotebookNameInput label="Имя заметки" disabled={navigating} onCommit={addNote} onCancel={() => creating = null} />            {/if}
        {#each filteredNotes as note (note.path)}
          {@const pinned = pinnedNotes.has(note.path)}
          {@const current = note.path === (browsingFiles ? hidden.preview?.path : activePath)}
          <div class="note-row" class:active={current}>
            {#if browsingFiles}
              <button type="button" class="note-card" title={note.path} aria-current={current ? 'true' : undefined}
                disabled={navigating} onclick={() => openNote(note.path)}>
                <span class="entry-label">{note.title}</span>
              </button>
            {:else if editing?.kind === 'note' && editing.path === note.path}
              <NotebookNameInput label="Новое имя заметки" initial={editing.title} disabled={navigating} onCommit={commitRename} onCancel={() => editing = null} />
            {:else}
              <button type="button" class="note-card" title={note.title} aria-current={note.path === activePath ? 'true' : undefined}
                disabled={navigating} onclick={() => openNote(note.path)}
                oncontextmenu={(event) => menu?.openEntryMenu(event, { kind: 'note', path: note.path }, note.title)}
                onkeydown={(event) => menu?.entryKey(event, { kind: 'note', path: note.path }, note.title)}
                ondblclick={() => beginRename({ kind: 'note', path: note.path }, note.title)}>
                <span class="entry-label">{note.title}</span>
                {#if pinned}<span class="pin-indicator" title="Закреплено" aria-hidden="true"><Icon name="pin" size={13} /></span>{/if}
              </button>
            {/if}
          </div>
        {:else}
          {#if !loading && creating !== 'note'}
            <p class="list-empty">{searchTerm ? 'Ничего не найдено' : browsingFiles ? 'В папке нет файлов' : selectedFolder ? 'В папке пока нет заметок' : 'Пока нет заметок'}</p>
          {/if}
        {/each}
      </div>
      <PanelDivider bind:width={() => listSize, value => noteListWidth = value}
        storageKey="my-simple-ai-note-list-width" label="Ширина списка заметок" minWidth={176} maxWidth={listLimit} />
    </section>
    <DeleteDialog bind:this={noteDeleteDialog} heading={pendingDelete?.kind === 'folder' ? 'Удалить папку?' : 'Удалить заметку?'} onDelete={deleteSelectedEntry} />
    <section class="document-panel" aria-label="Документ">
      {#if draft.conflict || errorMessage}
        <div class="error-banner" role="alert">
          {#if draft.conflict}
            Заметка изменена или удалена в другом приложении. Ваш текст остался в редакторе.
            <button type="button" class="button" disabled={navigating}
              title="Сохранить текущий текст в новой заметке в корне библиотеки" onclick={saveCopy}>Сохранить копию</button>
          {/if}
          {errorMessage}
        </div>
      {/if}
      {#if loading}
        <div class="loading"><i></i><span>Открываю заметку</span></div>
      {:else if browsingFiles}
        {@const file = hidden.preview}
        <div class="document-title"><h2>Только чтение</h2><p title={file?.path ?? selectedFolder}>{file?.path ?? selectedFolder}</p></div>
        {#if file?.error}
          <p role="alert" class="list-empty">{file.error}</p>
        {:else if file?.text}
          {#key file.path}
            <pre class="file-preview" aria-label={file.path} role="region">{file.text}</pre>
          {/key}
        {:else}
          <div class="empty"><Icon name="note" size={23} /><h2>{file ? 'Файл пуст' : 'Выберите файл'}</h2></div>
        {/if}
      {:else if activeNote}
        <div class="document-title"><h2>{activeNote.title}</h2><p title={activeNote.path}>{activeNote.path}</p></div>
        {#key activePath + "#" + editorRevision}
          <MarkdownEditor bind:this={editor} value={draft.content} fontSize={noteFontSize} onChange={draft.updateDraft} onZoom={changeNoteFontSize} />
        {/key}
      {:else}
        <div class="empty"><Icon name="note" size={23} /><h2>Выберите или создайте заметку</h2></div>
      {/if}
    </section>
  </div>
  <EntryMenu bind:this={menu} disabled={navigating || updating}
    {beginRename} {toggleEntryPin} {askToDeleteEntry} {isEntryPinned} />
  {#if drag.source}
    <div class="folder-drag-preview" aria-hidden="true" style:left={drag.preview.x + 'px'} style:top={drag.preview.y + 'px'}>
      <Icon name="folder" size={17} />
      <span>{drag.source.split('/').at(-1)}</span>
    </div>
  {/if}
{/if}
