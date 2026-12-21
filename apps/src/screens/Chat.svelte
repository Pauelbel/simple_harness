<script lang="ts">
  import { tick, type Snippet } from 'svelte'
  import { isTauri } from '@tauri-apps/api/core'
  import Icon from '../lib/Icon.svelte'
  import PanelDivider from '../lib/PanelDivider.svelte'
  import DeleteDialog from '../lib/DeleteDialog.svelte'
  import { createDialogues, temperatures, title } from '../lib/dialogues.svelte'
  import { imageRequest } from '../lib/model'
  import { statusLabels, type ModelLibrary } from '../lib/model-library.svelte'
  import ChatProjects from './ChatProjects.svelte'
  import type { Skills } from '../lib/skills.svelte'
  import Models from './Models.svelte'
  import ReplyProgress from './ReplyProgress.svelte'
  import ChatMarkdown from '../../../plugins/chat/ChatMarkdown.svelte'
  import AttachmentMenu from './ComposerAttachmentMenu.svelte'
  import Thumbnail from '../../../plugins/chat/Thumbnail.svelte'
  import { attachImage, maxImages } from '../../../plugins/chat/chat-images'

  let { active, library, skills, chat, systemPrompt, onSkills, onMemory, onSettings, navigation, tools, windowError }: {
    active: boolean; library: ModelLibrary; skills: Skills; chat:ReturnType<typeof createDialogues>; systemPrompt: string
    onSkills: () => void; onMemory: () => void; onSettings: () => void
    navigation: Snippet<[boolean]>; tools: Snippet; windowError: string
  } = $props()

  const profile = $derived(library.selected)
  const tabsKey = 'simple-harness.chat-tabs.v1'
  function initialTabs(): string[] {
    try {
      const saved = JSON.parse(localStorage.getItem(tabsKey) ?? 'null')
      const available = new Set(chat.chats.map(c => c.id))
      if (Array.isArray(saved)) return [...new Set<string>(saved.filter(id => available.has(id)))]
    } catch { /* Use the active chat when preferences cannot be read. */ }
    return []
  }
  const modelState = $derived(library.status(profile))
  const desktop = isTauri()
  const selected = $derived(chat.active)
  const chosenSkill = $derived(skills.items.find(s => s.id === selected.skill))
  const skillLabel = $derived(chosenSkill?.name ?? (selected.skill === 'auto' ? 'Авто' : 'Без навыка'))
  const temperature = $derived(temperatures.find(level => level.value === selected.temperature) ?? temperatures[0])
  const temperatureHelp = $derived(temperature.value === undefined
    ? 'Температура не задана. Модель использует свои настройки.'
    : 'Температура ' + temperature.value.toLocaleString('ru-RU') + '. Чем выше уровень, тем разнообразнее ответы.')
  const meter = $derived(chat.contextMeter(systemPrompt))
  const waiting = $derived(chat.pending?.id === selected.id)
  const empty = $derived(!selected.messages.length && !waiting)
  let tabIds = $state<string[]>(initialTabs())
  $effect(() => {
    if (!chat.readOnly) {
      try { localStorage.setItem(tabsKey, JSON.stringify(tabIds)) } catch { /* Keep this window's tabs available. */ }
    }
  })
  const tabs = $derived.by(() => {
    const sessions = new Map(chat.chats.filter(c => c.projectId === chat.project.id).map(c => [c.id, c]))
    return [...new Set([...tabIds, selected.id])].map(id => sessions.get(id)).filter(item => item !== undefined)
  })
  let query = $state('')
  let width = $state(220)
  let picking = $state(false)
  let adding = $state(false)
  let error = $state('')
  let deleting = ''
  let dialog: DeleteDialog
  let tabMenu: HTMLDivElement
  let menuId = $state('')
  let menuAnchor: HTMLButtonElement

  function openTabMenu(event: MouseEvent | KeyboardEvent, id: string) {
    event.preventDefault()
    menuAnchor = event.currentTarget as HTMLButtonElement
    const box = menuAnchor.getBoundingClientRect()
    menuId = id
    const x = event instanceof MouseEvent ? event.clientX : box.left
    const y = event instanceof MouseEvent ? event.clientY : box.bottom
    tabMenu.style.left = Math.max(4, Math.min(x, innerWidth - 152)) + 'px'
    tabMenu.style.top = Math.max(4, Math.min(y, innerHeight - 42)) + 'px'
    tabMenu.showPopover()
    void tick().then(() => tabMenu.querySelector('button')?.focus())
  }
  function askDelete(id: string) {
    if (chat.readOnly || adding || chat.isRunning(id)) return
    const item = chat.chats.find(c => c.id === id)
    if (!item) return
    const project = chat.projects.find(p => p.id === item.projectId)
    if (!project) return
    deleting = id
    void dialog.open('Удалить сеанс «' + title(item) + '» из проекта «' + project.name +
      '» вместе с историей и черновиком? Файлы памяти останутся на диске.')
  }
  function confirmDelete() {
    if (!chat.remove(deleting)) throw Error(chat.error || 'Не удалось удалить сеанс.')
    tabIds = tabIds.filter(id => id !== deleting)
  }
  let picker: HTMLDialogElement
  let input = $state<HTMLTextAreaElement>()
  let workspace: HTMLElement
  let log: HTMLDivElement
  const disabled = $derived(chat.readOnly || adding || !!chat.pending)
  const canSend = $derived(!disabled && chat.hasActive && !!profile.model && (!!selected.draft.trim() || !!selected.images.length))

  $effect(() => {
    if (!active || !selected.id || query) return
    for (const item of workspace.querySelectorAll('.chat-tab.current, .history-item.current')) {
      item.scrollIntoView({ block: 'nearest', inline: 'nearest' })
    }
  })
  let visibleChat = ''
  $effect.pre(() => {
    // Measure against the old transcript before the final answer replaces the preview.
    const id = active ? selected.id : ''
    if (id) followEnd(waiting || id !== visibleChat)
    visibleChat = id
  })
  function followEnd(force = false) {
    if (force || (active && log && log.scrollHeight - log.clientHeight - log.scrollTop < 64)) {
      void tick().then(() => { if (log) log.scrollTop = log.scrollHeight })
    }
  }
  function openChat(select: () => void) {
    const previous = selected.id
    select()
    error = query = ''
    tabIds = [...new Set([...tabIds, previous, chat.active.id])]
    void tick().then(() => input?.focus())
  }
  function newChat() {
    openChat(() => chat.create(chat.project.id))
  }
  function closeTab(id: string) {
    const fallback = tabs.findLast(item => item.id !== id)
    tabIds = tabIds.filter(key => key !== id)
    if (id !== selected.id) return
    if (fallback) chat.select(fallback.id)
    void tick().then(() => input?.focus())
  }
  async function pickModel() {
    picking = true
    await tick()
    picker.showModal()
  }
  async function addFiles(files: File[]) {
    if (!desktop || disabled || !files.length) return
    const room = selected
    if (files.length + room.images.length > maxImages) { error = 'Можно прикрепить до четырёх изображений.'; return }
    adding = true
    error = ''
    try {
      const photos = []
      for (const file of files) photos.push(await attachImage(file, imageRequest))
      room.images.push(...photos)
      chat.save()
    } catch (reason) { error = reason instanceof Error ? reason.message : String(reason) }
    finally { adding = false }
  }
  function paste(event: ClipboardEvent) {
    const files = Array.from(event.clipboardData?.files ?? [])
    if (desktop && files.length) { event.preventDefault(); void addFiles(files) }
  }
  function send(event: SubmitEvent) {
    event.preventDefault()
    if (!canSend) return
    error = ''
    const session = selected
    void chat.send({...profile}, systemPrompt).then(() => {
      if (active && selected === session && document.activeElement === document.body) input?.focus()
    })
  }
</script>

{#snippet author(model?:string, skill?:string)}
  <span class="author"><Icon name="assistant" size={16} />{model || 'Ассистент'}{#if skill} · {skill}{/if}</span>
{/snippet}
{#snippet responseHeading(model?:string,skill?:string,thought?:string)}
  {#if thought}
    <details class="response-heading">
      <summary>{@render author(model,skill)}<span><Icon name="chevron" size={14}/>Ход рассуждений</span></summary>
      <div class="reasoning">{thought}</div>
    </details>
  {:else}
    {@render author(model,skill)}
  {/if}
{/snippet}

<section class="chat-workspace" bind:this={workspace} hidden={!active} aria-label="Чат с моделью" style:--history-width={width + 'px'}>
  <div class="chat-brand"><Icon name="chat" size={17} />Simple Harness</div>
  <header class="chat-toolbar">
    <nav class="chat-tabs" aria-label="Открытые диалоги">
      {#each tabs as item (item.id)}
        <div class="chat-tab" class:current={item.id === selected.id}>
          <button type="button" class="chat-tab-select" aria-label={'Вкладка: ' + title(item)}
            title={chat.project.name + ' · ' + title(item)} aria-current={item.id === selected.id ? 'page' : undefined}
            aria-haspopup="menu" oncontextmenu={e => openTabMenu(e, item.id)}
            onkeydown={e => { if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) openTabMenu(e, item.id) }}
            onclick={() => openChat(() => chat.select(item.id))}>{title(item)}</button>
          {#if item.id !== selected.id || tabs.length > 1}
            <button type="button" class="chat-tab-close" title="Закрыть вкладку" aria-label={'Закрыть вкладку «' + title(item) + '»'}
              onclick={() => closeTab(item.id)}><Icon name="close" size={15}/></button>
          {/if}
        </div>
      {/each}
    </nav>
    <button class="chat-tool" type="button" aria-label="Открыть новый сеанс" title="Открыть новый сеанс"
      disabled={chat.readOnly || adding} onclick={newChat}><Icon name="plus" size={17} /></button>
    {@render tools()}
    <button class="chat-tool chat-memory" type="button" title="Память сеанса" aria-label="Память сеанса"
      disabled={!chat.hasActive} onclick={onMemory}><Icon name="memory" size={17}/></button>
    <button class="chat-tool chat-settings" type="button" title="Настройки" aria-label="Настройки"
      onclick={onSettings}><Icon name="settings" size={18}/></button>
  </header>
  <aside class="history" aria-label="Список чатов">
    <button class="button new-chat" type="button" disabled={chat.readOnly || adding}
      title={'Новый сеанс в проекте «' + chat.project.name + '»'} onclick={newChat}>
      <Icon name="plus" size={17} />Новый сеанс
    </button>
    {@render navigation(true)}
    <ChatProjects {chat} {adding} {openChat} {askDelete} bind:query/>
    <PanelDivider bind:width minWidth={170} maxWidth={320} label="Ширина списка чатов" storageKey="simple-harness.history-width" />
  </aside>

  <div class="conversation" class:is-empty={empty}>
    {#if windowError}<p class="error-banner" role="alert">{windowError}</p>{/if}
    <div class="transcript" role="log" aria-label="Сообщения чата" bind:this={log}>
      <div class="turns">
        {#each selected.messages as item}
          {#if item.role === 'user'}
            <div class="question"><span class="question-author">Вы</span>{item.content}{@render photos(item.images)}</div>
          {:else}
            <article class="answer">
              {@render responseHeading(item.model,item.skill,item.reasoning)}
              <ChatMarkdown content={item.content}/>
            </article>
          {/if}
        {/each}
        {#if !waiting && chat.memoryNotice}
          <div class="hint" role="status">{chat.memoryNotice}</div>
        {/if}
        {#if waiting && chat.pending}
          <div class="question"><span class="question-author">Вы</span>{chat.pending.user.content}{@render photos(chat.pending.user.images)}</div>
          <article class="answer" aria-busy="true">
            <ReplyProgress preview={chat.pending.preview} onGrow={followEnd}/>
          </article>
        {/if}
      </div>
    </div>
    {#if empty}
      <div class="greeting">
        <Icon name="assistant" size={32} />
        <h2>Чем помочь?</h2>
      </div>
    {/if}
    <div class="composer-wrap">
      {#if error}<p class="error-banner" role="alert">{error}</p>{/if}
      {#if chat.error || chat.unsaved}
        <div class="error-banner save-error" role="alert">
          {chat.error || 'Последние изменения не сохранены.'}
          {#if chat.unsaved}<button class="button" type="button" onclick={() => chat.save()}>Повторить сохранение</button>{/if}
        </div>
      {/if}
      {#if chat.memoryError}<p class="error-banner" role="status">{chat.memoryError}</p>{/if}
      {#if selected.lastRun && selected.lastRun.status !== 'running'}
        <p class="error-banner" role="status">{selected.lastRun.status === 'interrupted' ? 'Ответ прерван при выходе. Запрос не повторён.'
          : selected.lastRun.status === 'stopped' ? 'Ответ остановлен.' : selected.lastRun.detail || 'Не удалось получить ответ.'}</p>
        {#if selected.lastRun.partial}<details class="partial-reply">
          <summary>Неполный ответ</summary><ChatMarkdown content={selected.lastRun.partial}/>
        </details>{/if}
      {/if}
      {#if chat.hasActive}<form class="composer" onsubmit={send}>
        {#if !waiting && selected.images.length}
          <div class="photos">
            {#each selected.images as image (image.id)}
              <Thumbnail {image} request={imageRequest} remove={() => {
                selected.images = selected.images.filter(i => i.id !== image.id); chat.save()
              }}/>
            {/each}
          </div>
        {/if}
        {#if desktop}<div class="composer-attachment"><AttachmentMenu disabled={disabled} onFiles={addFiles}/></div>{/if}
        <textarea aria-label="Сообщение" rows="1" maxlength="24000" bind:this={input} readonly={waiting || chat.readOnly}
          placeholder={selected.images.length ? 'Подпись к изображению…' : 'Напишите сообщение…'}
          value={waiting ? '' : selected.draft} onpaste={paste} oninput={e => chat.updateDraft(e.currentTarget.value)}
          onkeydown={e => {
            if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
              e.preventDefault()
              if (!profile.model) void pickModel()
              else e.currentTarget.form?.requestSubmit()
            }
          }}></textarea>
        {#if waiting}
          <button type="button" class="send" aria-label="Остановить ответ" title="Остановить ответ"
            onclick={() => chat.stop()} disabled={chat.pending?.stopping}><Icon name="stop" size={18}/></button>
        {:else}
          <button type="submit" class="send" disabled={!canSend} title="Отправить" aria-label="Отправить"><Icon name="send" size={19}/></button>
        {/if}
      </form>
        <div class="composer-actions" role="group" aria-label="Параметры и контекст сообщения">
          {#if profile.model}<span hidden id="active-model-status">{profile.server} · {statusLabels[modelState]}</span>{/if}
          <button class="model-picker" type="button" onclick={pickModel}
            aria-describedby={profile.model ? 'active-model-status' : undefined}
            title={profile.model ? profile.model + ' · ' + profile.server + ' · ' + statusLabels[modelState] : 'Выбрать модель'}>
            {#if profile.model}<i class="model-dot" data-state={modelState} aria-hidden="true"></i>{:else}<Icon name="models" size={16}/>{/if}
            <span>{profile.model || 'Выбрать модель'}</span><Icon name="down" size={14}/>
          </button>
          {#if skills.items.length}
            <label class="skill-control">
              <Icon name="skills" size={16}/><span aria-hidden="true">{skillLabel}</span><Icon name="down" size={14}/>
              <select class="skill-picker" aria-label="Навык" title={'Навыки: ' + skillLabel} disabled={chat.readOnly}
                value={chosenSkill?.id ?? (selected.skill === 'auto' ? 'auto' : '')}
                onchange={e => { selected.skill = e.currentTarget.value; chat.save() }}>
                <option value="auto">Авто</option><option value="">Без навыка</option>
                {#each skills.items as skill}<option value={skill.id}>{skill.name}</option>{/each}
              </select>
            </label>
          {:else}
            <button type="button" class="skill-link" title="Создать навык" aria-label="Создать навык" onclick={onSkills}><Icon name="skills" size={16}/></button>
          {/if}
          <label class="temperature">
            <Icon name="temperature" size={16}/>
            <span aria-hidden="true">{temperature.label}</span>
            <Icon name="down" size={14}/>
            <select aria-label="Температура" title={temperatureHelp} disabled={chat.readOnly}
              value={temperature.value ?? ''} onchange={e => {
                selected.temperature = temperatures[e.currentTarget.selectedIndex].value
                chat.save()
              }}>
              {#each temperatures as level}<option value={level.value ?? ''}>{level.label}</option>{/each}
            </select>
          </label>
          {#if meter}
            {@const amount = '≈' + meter.units.toLocaleString('ru-RU') + ' / ' + meter.budget.window.toLocaleString('ru-RU')}
            {@const percent = Math.round(100 * meter.units / meter.budget.window)}
            <div class="context-meter" class:compressing={meter.compressing} aria-live="polite"
              title={'Оценка входа: ' + amount + '. Резерв ответа: ' + meter.budget.reserve.toLocaleString('ru-RU') + (meter.known ? '' : '. Фактическое окно модели не задано.')}>
              <span>{meter.compressing ? 'Сжатие…' : meter.compacted ? 'Сжато · Контекст' : 'Контекст'}</span>
              <progress aria-label="Использование окна контекста" aria-valuetext={amount}
                max={meter.budget.window} value={Math.min(meter.units,meter.budget.window)}></progress>
              <span class="context-percent">≈ {percent} %</span>
              {#if meter.attachments}<span class="context-images" title="Изображения учтены приблизительно">Вложения: {meter.attachments}</span>{/if}
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </div>
</section>

{#snippet photos(images?: import('../../../plugins/chat/chat-images').ChatImage[])}
  {#if images?.length}
    <div class="photos">{#each images as image (image.id)}<Thumbnail {image} request={imageRequest}/>{/each}</div>
  {/if}
{/snippet}

<dialog class="model-dialog" bind:this={picker} aria-label="Выбор модели" onclose={() => picking = false}>
  {#if picking}<Models {library} onClose={() => picker.close()}/>{/if}
</dialog>
<div class="entry-context chat-tab-menu" bind:this={tabMenu} popover="auto" role="menu" aria-label="Действия с чатом" tabindex="-1"
  onkeydown={e => { if (e.key === 'Escape') { e.preventDefault(); tabMenu.hidePopover(); menuAnchor.focus() } }}>
  <button type="button" role="menuitem" class="button quiet danger" disabled={chat.readOnly || adding || chat.isRunning(menuId)}
    onclick={() => { tabMenu.hidePopover(); menuAnchor.focus(); askDelete(menuId) }}>Удалить чат</button>
</div>
<DeleteDialog bind:this={dialog} heading="Удаление диалога" onDelete={confirmDelete}/>
