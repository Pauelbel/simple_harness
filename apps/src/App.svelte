<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window'
  import { invoke, isTauri } from '@tauri-apps/api/core'
  import { onMount } from 'svelte'
  import Chat from './screens/Chat.svelte'
  import Models from './screens/Models.svelte'
  import Skills from './screens/Skills.svelte'
  import Memory from './screens/Memory.svelte'
  import MemoryFolder from './screens/MemoryFolder.svelte'
  import { createDialogues, title } from './lib/dialogues.svelte'
  import { createMemory } from './lib/memory.svelte'
  import { createZoom } from './lib/interface-zoom.svelte'
  import { createSkills } from './lib/skills.svelte'
  import { SystemPrompt } from './lib/system-prompt.svelte'
  import { createModelLibrary } from './lib/model-library.svelte'
  import Notebook from './screens/Notebook.svelte'
  import { createExtensions, desktopPackages, packageLab } from './extensions/manager.svelte'
  import { checkUpdate, downloadUpdate, installUpdate, updatesEnabled } from './lib/bridge'
  import NotesSettings from './screens/NotesSettings.svelte'
  import GeneralSettings from './screens/GeneralSettings.svelte'
  import { interfaceFonts, findInterfaceFont } from './lib/interface-fonts'
  import ExtensionSettings from './screens/ExtensionSettings.svelte'
  import PluginFrame from './extensions/PluginFrame.svelte'
  import * as release from './extensions/release-plugins'
  import Icon from './lib/Icon.svelte'
  const labels = { chat: 'Чат', notes: 'Заметки', skills: 'Навыки', memory: 'Память', settings: 'Настройки' }
  type Section = keyof typeof labels | `plugin:${string}`
  const pages: (keyof typeof labels)[] = packageLab ? ['notes'] : ['chat', 'notes', 'skills', 'memory']
  let section: Section = $state(packageLab ? 'notes' : 'chat')
  const zoom = createZoom()
  const memory = createMemory()
  const skills = createSkills()
  const systemPrompt = packageLab ? undefined : new SystemPrompt()
  const library = createModelLibrary()
  const chat = createDialogues(skills, library, memory)
  let memoryTab = $state<'session'|'shared'|'folder'>('session')
  function refreshMemory() {
    if (section !== 'memory' || settingsBusy || memoryTab === 'folder') return
    const current = memoryTab === 'shared' ? memory : chat.memory
    if (!current.analyzing) void current.reload()
  }
  let settingsBusy = $state(false)

  let notebook: Notebook | undefined = $state()
  const hiddenFoldersKey = 'my-simple-ai.show-hidden-folders'
  let showHidden = $state(false)
  let hiddenFoldersError = $state('')

  function reportHiddenFoldersError(message: string) {
    hiddenFoldersError = message
    console.error(message)
  }

  try {
    showHidden = localStorage.getItem(hiddenFoldersKey) === 'true'
  } catch {
    reportHiddenFoldersError('Не удалось прочитать настройку. Скрытые папки не показаны.')
  }

  function setShowHidden(value: boolean) {
    showHidden = value
    try {
      localStorage.setItem(hiddenFoldersKey, String(value))
      hiddenFoldersError = ''
    } catch {
      reportHiddenFoldersError('Не удалось сохранить настройку. Изменение действует до перезапуска приложения.')
    }
  }

  const extensions = createExtensions()
  let interfaceFont = $state('system')
  let settingsTab = $state('general')
  let dark = $state(true)
  let closing = false
  let windowError = $state('')
  const selectedId = $derived.by(() => section === 'settings' ? settingsTab : section.slice('plugin:'.length))
  const selectedModule = $derived(extensions.enabled.find(entry => entry.manifest.id === selectedId))
  const selectedPackage = $derived(release.releaseId(selectedModule?.manifest.id))
  const note = $derived(notebook?.status())
  const busy = $derived(note?.openingNote || note?.createBusy || note?.deletingNote)
  const desktop = isTauri()
  let canUpdate = $state(false)
  let updateVersion = $state<string | null>(null)
  let checking = $state(false)
  let downloading = $state(false)
  let updateReady = $state(false)
  let updating = $state(false)
  let updateMessage = $state('')

  $effect(() => {
    if (section.startsWith('plugin:') && !selectedModule) section = 'notes'
  })

  function changeInterfaceFont(font: string) {
    if (!findInterfaceFont(font)) return
    interfaceFont = font
    try { localStorage.setItem('my-simple-ai.interface-font', font) } catch { /* use for this session */ }
  }

  function toggleTheme() {
    dark = !dark
    try {
      localStorage.setItem('my-simple-ai.theme', dark ? 'dark' : 'light')
    } catch {
      // The current theme still applies when local storage is unavailable.
    }
  }

  let createSkill = $state(false)
  function changeSection(next: Section, startSkill = false) {
    if (settingsBusy || note?.openingNote) return
    if (section === 'chat' && next !== 'chat' && !chat.flush()) return
    if (section === 'notes' && next !== 'notes') notebook?.leave()
    createSkill = next === 'skills' && startSkill
    if (next === 'memory' && section !== next) {
      memoryTab = 'session'
      if (!chat.memory.analyzing) void chat.memory.reload()
    }
    section = next
  }

  async function requestExit(quit = false) {
    if (closing || updating) return
    windowError = ''
    if (settingsBusy || busy) {
      if (quit) await getCurrentWindow().show()
      windowError = 'Дождитесь окончания операции и повторите выход.'
      return
    }
    if (!chat.flush()) {
      changeSection('chat')
      await getCurrentWindow().show()
      return
    }
    if (memory.saving || chat.memory.saving) {
      windowError = 'Дождитесь сохранения памяти.'
      if (quit) await getCurrentWindow().show()
      return
    }
    closing = true
    try {
      if (await notebook?.persistLatest()) await invoke('close_window', { quit })
      else {
        changeSection('notes')
        await getCurrentWindow().show()
      }
    } catch {
      windowError = 'Не удалось закрыть приложение.'
      await getCurrentWindow().show()
    } finally {
      closing = false
    }
  }

  async function showUpdateSettings(button: HTMLButtonElement, tab: 'general' | 'plugins') {
    button.closest('details')?.removeAttribute('open')
    await changeSection('settings')
    if (section === 'settings') settingsTab = tab
  }

  async function lookForUpdate(manual = false) {
    if (checking || downloading || updateReady || updating || !canUpdate) return
    checking = true
    if (manual) updateMessage = ''
    try {
      updateVersion = await checkUpdate()
      if (manual && !updateVersion) updateMessage = 'Установлена последняя версия'
    } catch {
      if (manual) updateMessage = 'Не удалось проверить обновления'
    } finally {
      checking = false
    }
  }

  async function downloadAvailableUpdate() {
    if (downloading || checking || updateReady || !updateVersion) return
    downloading = true
    updateMessage = 'Скачиваю обновление…'
    try {
      await downloadUpdate()
      updateReady = true
      updateMessage = 'Обновление скачано'
    } catch {
      updateMessage = 'Не удалось скачать обновление. Попробуйте ещё раз.'
    } finally {
      downloading = false
    }
  }

  async function applyUpdate() {
    if (updating || busy || note?.saving || !updateReady) return
    if (!chat.flush()) {
      updateMessage = 'Сохраните историю чата перед обновлением'
      return
    }
    updating = true
    updateMessage = 'Сохраняю заметку и устанавливаю обновление…'
    try {
      if (!(await notebook?.persistLatest())) {
        updateMessage = 'Сохраните заметку перед обновлением'
        return
      }
      await installUpdate()
      updateReady = false
      updateVersion = null
      updateMessage = 'Обновление установлено'
    } catch {
      updateMessage = 'Не удалось установить обновление. Попробуйте ещё раз.'
    } finally {
      updating = false
    }
  }

  onMount(() => {
    try {
      dark = localStorage.getItem('my-simple-ai.theme') !== 'light'
    } catch {
      // Use the default theme when local storage is unavailable.
    }
    try {
      const font = localStorage.getItem('my-simple-ai.interface-font')
      if (findInterfaceFont(font) && font) interfaceFont = font
    } catch { /* use the default system font */ }
    const beforeUnload = (event: BeforeUnloadEvent) => {
      if (!chat.flush()) event.preventDefault()
    }
    window.addEventListener('beforeunload', beforeUnload)
    window.addEventListener('pagehide', chat.flush)
    window.addEventListener('focus', refreshMemory)
    void extensions.refresh()
    const catalogTimer = packageLab ? setInterval(() => { void extensions.refresh() }, 4 * 60 * 60 * 1000) : undefined
    let disposed = false
    let updateTimer: ReturnType<typeof setInterval> | undefined
    const unlistenClose = desktop
      ? getCurrentWindow().onCloseRequested(async (event) => {
        event.preventDefault()
        await requestExit()
      }).catch(() => undefined)
      : undefined
    const unlistenQuit = desktop
      ? getCurrentWindow().listen('exit-requested', () => void requestExit(true))
      : undefined
    void updatesEnabled().then((enabled) => {
      if (disposed || !enabled) return
      canUpdate = true
      void lookForUpdate()
      updateTimer = setInterval(() => { void lookForUpdate() }, 4 * 60 * 60 * 1000)
    }).catch(() => {})
    return () => {
      window.removeEventListener('beforeunload', beforeUnload)
      window.removeEventListener('pagehide', chat.flush)
      window.removeEventListener('focus', refreshMemory)
      disposed = true
      clearInterval(updateTimer)
      clearInterval(catalogTimer)
      void unlistenClose?.then((unlisten) => unlisten?.())
      void unlistenQuit?.then(unlisten => unlisten())
    }
  })
</script>

{#snippet pluginIcon(path: string | undefined, size: number)}
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
    stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d={path || 'M4 4h6a2 2 0 1 1 4 0h6v6a2 2 0 1 0 0 4v6h-6a2 2 0 1 0-4 0H4v-6a2 2 0 1 1 0-4z'} />
  </svg>
{/snippet}

<svelte:head><title>Simple Harness</title></svelte:head>

{#snippet navigation(compact: boolean)}
    <nav class={compact ? 'chat-nav' : 'nav-stack'} aria-label="Разделы приложения">
      {#each (compact ? pages.filter(item=>item!=='chat') : pages) as item}
        <button class:active={section === item} class="rail-button" title={labels[item]} aria-label={labels[item]}
          aria-current={section === item ? 'page' : undefined} onclick={() => changeSection(item)}>
          <Icon name={item === 'notes' ? 'note' : item} size={20}/><span>{labels[item]}</span>
        </button>
      {/each}
      {#each extensions.shortcuts as { manifest, sidebar } (manifest.id)}
        {@const route = `plugin:${manifest.id}` as const}
        <button class="rail-button plugin-shortcut" class:active={section === route}
          title={manifest.label} aria-label={manifest.label} aria-current={section === route ? 'page' : undefined}
          onclick={() => changeSection(route)}>{@render pluginIcon(sidebar?.iconPath, 18)}{#if compact}<span>{manifest.label}</span>{/if}</button>
      {/each}
      {#if !compact}<button class:active={section === 'settings'} class="rail-button" title="Настройки" aria-label="Настройки"
        aria-current={section === 'settings' ? 'page' : undefined}
        onclick={() => changeSection('settings')}><Icon name="settings" size={20} /><span>Настройки</span></button>{/if}
    </nav>
{/snippet}

{#snippet topTools()}
      <div class="top-actions">
        {#if updateVersion || extensions.updates.length}
          <details class="updates-control">
            <summary class="button primary">Доступны обновления</summary>
            <div class="updates-menu" aria-label="Доступные обновления">
              {#if updateVersion}
                <button class="button" disabled={settingsBusy || updating}
                  onclick={(event) => showUpdateSettings(event.currentTarget, 'general')}>Приложение · {updateVersion}</button>
              {/if}
              {#if extensions.updates.length}
                <button class="button" disabled={settingsBusy || updating}
                  onclick={(event) => showUpdateSettings(event.currentTarget, 'plugins')}>Плагины · {extensions.updates.length}</button>
              {/if}
            </div>
          </details>
        {/if}
        {#if section === 'settings' && canUpdate && settingsTab === 'general'}
          {#if updateReady}
            <button class="button primary" disabled={updating || settingsBusy || busy || note?.saving} onclick={applyUpdate}>
              {updating ? 'Устанавливаю…' : 'Перезапустить для обновления'}
            </button>
          {:else if updateVersion}
            <button class="button primary" disabled={downloading || checking} onclick={downloadAvailableUpdate}>
              {downloading ? 'Скачиваю…' : `Обновить до ${updateVersion}`}
            </button>
          {:else}
            <button class="button update-check" disabled={checking || updating} onclick={() => lookForUpdate(true)}>
              {checking ? 'Проверяю…' : 'Проверить обновления'}
            </button>
          {/if}
        {/if}
        {#if section === 'notes' && note?.activeNote}
          <div class:dirty={note.dirty} class="save-state"><i></i>{note.saving ? 'Сохранение…' : note.dirty ? 'Не сохранено' : 'Сохранено'}</div>
        {/if}
      </div>
{/snippet}

<div class:light={!dark} class:chat-mode={section === 'chat'} class="app-frame" data-interface-font={interfaceFont} style:font-family={(findInterfaceFont(interfaceFont) ?? interfaceFonts[0]).family}>
  {#if section !== 'chat'}<aside class="rail" aria-label="Основное меню" inert={updating}>
    {@render navigation(false)}
  </aside>{/if}

  {#if zoom.notice}<div class="zoom-notice" role="status">{zoom.notice}</div>{/if}
  <main class="workspace">
    {#if section !== 'chat'}<header class="topbar">
      <div class="title-block">
        <h1>{section in labels ? labels[section as keyof typeof labels] : selectedModule?.manifest.label}</h1>
        {#if section === 'settings' && canUpdate && settingsTab === 'general'}<p aria-live="polite">{updateMessage}</p>{/if}
        {#if windowError}<p role="alert">{windowError}</p>{/if}
      </div>
      {@render topTools()}
    </header>{/if}

    {#if systemPrompt}
      <Chat active={section === 'chat'} {library} {skills} {chat} systemPrompt={systemPrompt.saved}
        onSkills={() => changeSection('skills', true)} onMemory={() => changeSection('memory')}
        onSettings={() => changeSection('settings')} navigation={navigation} tools={topTools} {windowError} />
    {/if}
    {#if section === 'skills'}
      <Skills {skills} {createSkill}/>
    {:else if section === 'memory'}
      <div class="settings-panel">
        <nav class="settings-nav memory-tabs" aria-label="Разделы памяти">
          {#each ['session', 'shared', 'folder'] as tab}
            <button class="button" class:primary={memoryTab === tab} aria-pressed={memoryTab === tab} disabled={settingsBusy}
              onclick={() => { memoryTab = tab as typeof memoryTab; refreshMemory() }}>
              {tab === 'session' ? 'Память сеанса' : tab === 'shared' ? 'Общая память' : 'Папка памяти'}
            </button>
          {/each}
        </nav>
        {#if memoryTab === 'folder'}
          <MemoryFolder disabled={updating || chat.memoryBusy} bind:busy={settingsBusy} onChange={chat.reloadMemory}/>
        {:else}
          {#key memoryTab}
            <Memory memory={memoryTab === 'shared' ? memory : chat.memory}
              session={memoryTab === 'shared' ? undefined : chat.project.name + ' / ' + title(chat.active)} />
          {/key}
        {/if}
      </div>
    {:else if section === 'settings' || section.startsWith('plugin:')}
      <div class="settings-panel">
        {#if section === 'settings'}
          <nav class="settings-nav" aria-label="Разделы настроек">
            {#each extensions.tabs as tab (tab.id)}
              {@const icon = extensions.enabled.find(item => item.manifest.id === tab.id)?.sidebar?.iconPath}
              <button class="button" class:primary={settingsTab === tab.id} aria-pressed={settingsTab === tab.id}
                disabled={settingsBusy || updating} onclick={() => settingsTab = tab.id}>{#if icon}{@render pluginIcon(icon, 15)}{/if}{tab.label}</button>
            {/each}
          </nav>
        {/if}
        {#if desktopPackages && selectedPackage && selectedModule}
          {@const view = section === 'settings' ? 'settings' : 'workspace'}
          {#key selectedPackage + view + selectedModule.version}
            <PluginFrame id={selectedPackage} title={selectedModule.manifest.label} {view} {dark} plugins={extensions.modules} />
          {/key}
        {:else if packageLab && selectedModule}
          {#await import('../../plugins/Preview.svelte') then preview}
            <preview.default id={selectedModule.manifest.id} modules={extensions.modules} />
          {:catch}
            <p class="error-banner" role="alert">Не удалось загрузить предпросмотр.</p>
          {/await}
        {:else if settingsTab === 'notes'}
          <NotesSettings {showHidden} {hiddenFoldersError} onShowHidden={setShowHidden}
            onChange={async path => { await notebook!.updateNotesFolder(path); await chat.reloadMemory() }}
            disabled={updating || chat.memoryBusy} bind:busy={settingsBusy} />
        {:else if settingsTab === 'models' && !packageLab}
          <div class="settings-content"><Models {library}/></div>
        {:else if packageLab && settingsTab === 'plugins'}
          <ExtensionSettings modules={extensions.modules} catalog={extensions.catalog} updates={extensions.updates}
            catalogStatus={extensions.status} checking={extensions.checking} disabled={updating || settingsBusy}
            onReconnect={entry => extensions.enable(entry.manifest.id, true)}
            onDisconnect={id => extensions.enable(id, false)} onDelete={extensions.remove}
            onApply={extensions.install} onRefresh={extensions.refresh} />
        {:else}
          <GeneralSettings {zoom} {systemPrompt} {dark} font={interfaceFont} disabled={updating} onToggleTheme={toggleTheme} onFont={changeInterfaceFont} />
        {/if}
      </div>
    {/if}
    <Notebook bind:this={notebook} active={section === 'notes'} {updating} {showHidden} />
  </main>
</div>

<style>
  .rail { min-height: 0; overflow-y: auto; scrollbar-width: thin; }
  .memory-tabs { flex-wrap: nowrap; overflow-x: auto; }
  .memory-tabs .button { flex: none; }
  .memory-tabs [aria-pressed="true"] { font-weight: 600; }
</style>
