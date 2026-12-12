<script lang="ts">
  import { tick, type Snippet } from 'svelte'
  import { invoke, isTauri } from '@tauri-apps/api/core'
  import Icon from '../lib/WorkspaceIcon.svelte'
  import PanelDivider from '../lib/PanelDivider.svelte'
  import { createDialogues, temperatures, title } from '../lib/dialogues.svelte'
  import { imageRequest } from '../lib/model'
  import { modelId, statusLabels, type ModelLibrary } from '../lib/model-library.svelte'
  import type { BudgetTuning } from '../lib/context-budget'
  import type { BotFields } from '../lib/bot-history'
  import BotEditor from './BotEditor.svelte'
  import DeleteDialog from '../lib/DeleteDialog.svelte'
  import BotAvatar from './BotAvatar.svelte'
  import type { Skills } from '../lib/skills.svelte'
  import Models from './Models.svelte'
  import ReplyProgress from './ReplyProgress.svelte'
  import ChatMarkdown from '../../../plugins/chat/ChatMarkdown.svelte'
  import { selectExcerpts, type DocumentExcerpts } from '../lib/document-excerpts'
  import AttachmentMenu from './ComposerAttachmentMenu.svelte'
  import Thumbnail from '../../../plugins/chat/Thumbnail.svelte'
  import { attachImage, maxImages } from '../../../plugins/chat/chat-images'

  let { active, library, skills, chat, systemPrompt, onSkills, onSettings, navigation, tools, windowError }: {
    active: boolean; library: ModelLibrary; skills: Skills; chat:ReturnType<typeof createDialogues>; systemPrompt: string
    onSkills: () => void; onSettings: () => void
    navigation: Snippet<[boolean]>; tools: Snippet; windowError: string
  } = $props()

  const bot = $derived(chat.bot)
  const profile = $derived(bot?.modelId
    ? library.saved.find(item => modelId(item) === bot.modelId) ?? {...library.selected, model:''}
    : library.selected)
  let botEditor: BotEditor
  let botDelete: DeleteDialog
  let deletingBot = ''
  const findBot = (id: string) => chat.bots.find(item => item.id === id)
  const initialScope = () => chat.bot ? 'bots' as const : 'sessions' as const
  const tabsKey = 'simple-harness.chat-tabs.v1'
  function initialTabs(): string[] {
    try {
      const saved = JSON.parse(localStorage.getItem(tabsKey) ?? 'null')
      if (Array.isArray(saved)) return [...new Set<string>(saved.filter(id => chat.chats.some(c => c.id === id)))]
    } catch { /* Use the active chat when preferences cannot be read. */ }
    return chat.bot ? chat.chats.filter(c => c.botId === chat.bot?.id).map(c => c.id).reverse() : []
  }
  let scope = $state<'sessions'|'bots'>(initialScope())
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
  type TaskStatus = [request:string, status:string, attempt:number]
  let task = $state<TaskStatus | null>(null)
  const limitReasons:Record<string,string>={tokens:'Запрос не отправлен: модель не гарантирует общий максимум токенов.',time_unknown:'Время истекло или вызов прервался. Исход у модели неизвестен; повтор заблокирован.',steps:'Исчерпан лимит шагов.',attempts:'Исчерпан лимит попыток.',time:'Исчерпан лимит времени.',loop:'Остановлен повтор того же запроса без новых данных.'}
  let checkpoint = $state<{message:string,updates:string[],answer:string,reason?:string} | null>(null)
  type SaveCall = {request:number,attempt:number,decision:string|null,reason:string|null,status:string}
  let saveCall = $state<SaveCall|null>(null)
  let saveRefresh = $state(0)
  const lastReplyRequest = $derived(selected.messages.at(-1)?.role === 'assistant'
    ? selected.messages.slice().reverse().find(entry => entry.role === 'user' && entry.turnId)?.turnId : undefined)
  let saveParent = $state<string | undefined>()
  let updateText = $state('')
  let submitting = $state(false)
  $effect(() => {
    const binding = {botId:bot?.id, chatId:selected.id}
    const live = chat.pending?.runId
    const last = lastReplyRequest
    void saveRefresh
    saveCall = null
    saveParent = undefined
    checkpoint = null
    task = null
    updateText = ''
    if (!active || !desktop || !bot?.registeredChatId) return
    let closed = false
    let timer: ReturnType<typeof setTimeout>
    async function refresh() {
      const value = await invoke<TaskStatus | null>('chat_registered_status',{binding}).catch(()=>null)
      const detail = await invoke<{request:string,message:string,result:string|null,updates:string[],completed:boolean,limit_reason?:string}|null>('chat_recovery_detail',{binding}).catch(()=>null)
      const parent = value?.[0] ?? last
      const call = parent ? await invoke<SaveCall|null>('chat_save_call',{binding,parent}).catch(()=>null) : null
      if (closed) return
      saveParent = parent
      saveCall = call
      if(detail) {
        const messages = JSON.parse(detail.message) as {content:string}[]
        const message=messages.at(-1)?.content ?? ''
        const answer=detail.result ? JSON.parse(detail.result) : null
        checkpoint = {message,reason:detail.limit_reason,updates:detail.updates,answer:answer?.content ?? ''}
        if(detail.completed && answer && !live && chat.saveRecovered(binding.chatId,detail.request,message,detail.updates,answer)){
          await invoke('chat_acknowledge_result',{binding,request:detail.request,displayed:true})
          if(closed) return
          checkpoint=null
        }
      }else checkpoint=null
      task = value
      if (live || value || detail?.completed) timer = setTimeout(refresh, 750)
    }
    if(live)void refresh()
    else void chat.reconcileDisplayed({botId:bot.id,chatId:selected.id}).then(()=>{if(!closed)void refresh()}).catch(e=>{if(!closed)error=String(e)})
    return () => { closed = true; clearTimeout(timer) }
  })
  async function saveResult(action:'request'|'approve'|'deny'|'resume') {
    if (!bot || !saveParent || submitting) return
    const binding = {botId:bot.id,chatId:selected.id}
    const parent = saveParent
    submitting = true
    try {
      if (action === 'request') await invoke('chat_request_save',{binding,parent})
      else if (saveCall) await invoke('chat_resolve_save',{binding,parent,request:saveCall.request,
        attempt:saveCall.attempt,approve:action === 'resume' ? null : action === 'approve'})
    } catch (e) { if (selected.id === binding.chatId) error = String(e) }
    finally { submitting = false; saveRefresh++ }
  }
  async function recover(resume:boolean) {
    if (!task || !bot || submitting) return
    const chatId = selected.id
    submitting = true
    try {
      await invoke('chat_registered_recover',{
        binding:{botId:bot.id,chatId},request:task[0],resume
      })
    } catch (e) { error = String(e) }
    finally { submitting = false }
  }
  async function submitUpdate(event: SubmitEvent) {
    event.preventDefault()
    const message = updateText.trim()
    if (!task || !bot || !message || submitting) return
    submitting = true
    try {
      await invoke('chat_registered_update',{binding:{botId:bot.id,chatId:selected.id},parent:task[0],request:crypto.randomUUID(),message})
      if (updateText.trim() === message) updateText = ''
    } catch (e) { error = String(e) }
    finally { submitting = false }
  }
  const empty = $derived(!selected.messages.length && !waiting)
  let tabIds = $state<string[]>(initialTabs())
  $effect(() => {
    if (!chat.readOnly) {
      try { localStorage.setItem(tabsKey, JSON.stringify(tabIds)) } catch { /* Keep this window's tabs available. */ }
    }
  })
  const tabs = $derived(chat.chats
    .filter(c => c.id === selected.id || tabIds.includes(c.id))
    .sort((a, b) => tabIds.indexOf(a.id) - tabIds.indexOf(b.id)))
  let query = $state('')
  let width = $state(220)
  let picking = $state(false)
  let adding = $state(false)
  let error = $state('')
  let deleting = $state('')
  let deleteError = $state('')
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
    deleteError = ''
    deleting = id
    dialog.showModal()
  }
  async function confirmDelete() {
    if (!await chat.remove(deleting).catch(e => { deleteError = String(e); return false })) {
      deleteError = deleteError || chat.error || 'Не удалось удалить диалог.'
      return
    }
    tabIds = tabIds.filter(id => id !== deleting)
    dialog.close()
    void tick().then(() => input?.focus())
  }
  let dialog: HTMLDialogElement
  let picker: HTMLDialogElement
  let input = $state<HTMLTextAreaElement>()
  let log: HTMLDivElement
  const visible = $derived(chat.chats.filter(c => {
    if (c.botId) return false
    return !query || (title(c) + ' ' + c.messages.map(m => m.content).join(' '))
      .toLowerCase().includes(query.trim().toLowerCase())
  }))
  const disabled = $derived(chat.readOnly || adding || !!chat.pending)
  const canSend = $derived(!disabled && chat.hasActive && !!profile.model && (!!selected.draft.trim() || !!selected.images.length))

  $effect(() => {
    if (!active || !log) return
    const chatId = selected.id
    const turns = selected.messages.length
    if (waiting || turns || chatId) void tick().then(() => { if (log) log.scrollTop = log.scrollHeight })
  })
  function followEnd() {
    if (active && log && log.scrollHeight - log.clientHeight - log.scrollTop < 64) {
      void tick().then(() => { if (log) log.scrollTop = log.scrollHeight })
    }
  }
  function recordSelection(previous: string, related:string[] = []) {
    const next = chat.active.id
    const ids = [...new Set([...tabIds, previous, ...related, next])]
    tabIds = ids.filter(id => chat.chats.some(c => c.id === id))
    void tick().then(() => input?.focus())
  }
  async function selectBot(id: string) {
    error = query = ''
    const previous = selected.id
    try { await chat.selectBot(id) } catch (e) { error = String(e); return }
    scope = 'bots'
    recordSelection(previous,chat.chats.filter(c=>c.botId===id).map(c=>c.id).reverse())
  }
  async function storeBot(fields: BotFields, id?: string, model?: string, contextWindow?:number, providerWindow?:number,tuning?:BudgetTuning) {
    const previous = selected.id
    await chat.storeBot(fields, id, model, contextWindow, providerWindow,tuning)
    query = ''
    if (!id) { scope = 'bots'; recordSelection(previous) }
  }
  function choose(id: string) {
    error = query = ''
    const previous = selected.id
    chat.select(id)
    scope = chat.bot ? 'bots' : 'sessions'
    recordSelection(previous)
  }
  async function newChat(botId = '') {
    error = query = ''
    const previous = selected.id
    try { await chat.create(botId) } catch (e) { error = String(e); return }
    recordSelection(previous)
  }
  function newFromHeader() {
    if (scope==='bots' && !bot) return botEditor.open()
    newChat(scope==='bots' ? bot?.id : '')
  }
  async function closeTab(id: string) {
    tabIds = tabIds.filter(key => key !== id)
    if (id !== selected.id) return
    const fallback = tabIds.at(-1)
    if (fallback) {
      chat.select(fallback)
      scope = chat.bot ? 'bots' : 'sessions'
    } else { try { await chat.create(selected.botId,id) } catch (e) { error = String(e) } }
    void tick().then(() => input?.focus())
  }
  async function pickModel() {
    if (bot?.modelId) return botEditor.open(bot,true)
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
  let attachment=$state<{chatId:string;query:string;server:string;model:string;data:DocumentExcerpts}>()
  const currentDocument=$derived(attachment?.chatId===selected.id ? attachment : undefined)
  async function addDocument(file:File){
    if(disabled || !bot?.registeredChatId || profile.compatible)return
    const chatId=selected.id,query=selected.draft.trim(),{server,model}=profile
    attachment=undefined;adding=true;error=''
    try{
      const data=await selectExcerpts(file,query)
      if(selected.id===chatId)attachment={chatId,query,server,model,data}
    }catch(e){if(selected.id===chatId)error=e instanceof Error ? e.message : String(e)}
    finally{adding=false}
  }
  function paste(event: ClipboardEvent) {
    const files = Array.from(event.clipboardData?.files ?? [])
    if (desktop && files.length) { event.preventDefault(); void addFiles(files) }
  }
  type TaskSkill = { id: string; name: string }
  let taskSkills = $state<{chatId:string; versions:TaskSkill[]; selected:string}>()
  async function openTaskSkills() {
    const {id:chatId,botId} = selected
    try {
      const versions = await invoke<TaskSkill[]>('chat_task_skill_choices',{binding:{chatId,botId}})
      if (chat.active.id === chatId) taskSkills = {chatId, versions, selected:''}
    } catch (e) { error = String(e) }
  }

  function send(event: SubmitEvent) {
    event.preventDefault()
    if (!canSend) return
    error = ''
    const version = bot?.registeredChatId && taskSkills?.chatId === selected.id ? taskSkills.selected : ''
    if(currentDocument && (currentDocument.query!==selected.draft.trim() || currentDocument.server!==profile.server || currentDocument.model!==profile.model || profile.compatible)){error='Вопрос или модель изменились. Выберите цитаты заново или уберите документ.';return}
    const excerpts=currentDocument?.data
    attachment=undefined
    taskSkills = undefined
    void chat.send({...profile}, systemPrompt, version || undefined,excerpts).then(() => { if (active) input?.focus() })
  }
</script>

{#snippet author(model?:string, skill?:string)}
  <span class="author"><Icon name="assistant" size={16} />{model || 'Ассистент'}{#if skill} · {skill}{/if}</span>
{/snippet}
{#snippet responseHeading(model?:string,skill?:string,thought?:string)}
  {#if thought}
    <details class="response-heading">
      <summary>{@render author(model,skill)}<span>Ход рассуждений</span></summary>
      <div class="reasoning">{thought}</div>
    </details>
  {:else}
    {@render author(model,skill)}
  {/if}
{/snippet}

<section class="chat-workspace" hidden={!active} aria-label="Чат с моделью" style:--history-width={width + 'px'}>
  <div class="chat-brand"><Icon name="chat" size={17} />Simple Harness</div>
  <header class="chat-toolbar">
    <nav class="chat-tabs" aria-label="Открытые диалоги">
      {#each tabs as item (item.id)}
        {@const owner = findBot(item.botId)}
        <div class="chat-tab" class:current={item.id === selected.id}>
          <button type="button" class="chat-tab-select" aria-label={'Вкладка: ' + title(item)} title={owner ? owner.title + ' · ' + title(item) : title(item)} aria-current={item.id === selected.id ? 'page' : undefined}
            aria-haspopup="menu" oncontextmenu={e => openTabMenu(e, item.id)}
            onkeydown={e => { if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) openTabMenu(e, item.id) }}
            onclick={() => choose(item.id)}>{#if owner}<BotAvatar avatar={owner.avatar} size={18}/>{/if}<span>{title(item)}</span></button>
          {#if item.id !== selected.id || tabs.length > 1}
            <button type="button" class="chat-tab-close" title="Закрыть вкладку" aria-label={'Закрыть вкладку «' + title(item) + '»'}
              onclick={() => closeTab(item.id)}>×</button>
          {/if}
        </div>
      {/each}
    </nav>
    <button class="chat-tool" type="button" aria-label={scope==='bots' ? (bot ? 'Новый чат бота' : 'Добавить бота') : 'Открыть новый сеанс'}
      title={scope==='bots' ? (bot ? 'Новый чат бота' : 'Добавить бота') : 'Открыть новый сеанс'}
      disabled={chat.readOnly || adding} onclick={newFromHeader}><Icon name="plus" size={17} /></button>
    {@render tools()}
    <button class="chat-tool chat-settings" type="button" title="Настройки" aria-label="Настройки"
      onclick={onSettings}><Icon name="settings" size={18}/></button>
  </header>
  <aside class="history" aria-label="Список чатов">
    <button class="new-chat" type="button" disabled={chat.readOnly || adding} onclick={() => scope==='bots' ? botEditor.open() : newChat()}>
      <Icon name="plus" size={18} />{scope==='bots' ? 'Создать бота' : 'Новый сеанс'}
    </button>
    {@render navigation(true)}
    <div class="chat-scopes" role="group" aria-label="Тип переписки">
      <button type="button" aria-pressed={scope==='sessions'} onclick={()=>{ scope='sessions'; query='' }}>Сеансы</button>
      <button type="button" aria-pressed={scope==='bots'} onclick={()=>{ scope='bots'; query='' }}>Боты</button>
    </div>
    {#if scope==='sessions'}
    <label class="history-search"><Icon name="search" size={15}/>
      <input type="search" placeholder="Поиск по чатам" aria-label="Поиск по чатам" bind:value={query} />
    </label>
    <div class="history-list">
      {#each visible as item (item.id)}
        {@const label = title(item)}
        <div class="history-item" class:current={item.id === selected.id}>
          <button class="open-chat" aria-label={label === 'Новый сеанс' ? 'Пустой сеанс' : label} title={label}
            aria-current={item.id === selected.id ? 'page' : undefined} onclick={() => choose(item.id)}>
            <Icon name="chat" size={15} /><span>{label}</span>
          </button>
          <button class="list-delete" disabled={adding || chat.isRunning(item.id)} aria-label={'Удалить чат «' + label + '»'}
            onclick={() => askDelete(item.id)}><Icon name="trash" size={14}/></button>
        </div>
      {:else}{#if query}<p class="hint">Диалогов не найдено</p>{/if}{/each}
    </div>
    {:else}
      <div class="history-list" aria-label="Список ботов">
        {#each chat.bots as item (item.id)}
          <div class="history-item bot-row" class:current={item.id===bot?.id}>
            <button type="button" class="open-chat" aria-label={item.title} title={item.title}
              aria-current={item.id===bot?.id ? 'page' : undefined} onclick={()=>selectBot(item.id)}>
              <BotAvatar avatar={item.avatar} size={23}/><span>{item.title}</span>
            </button>
            <button type="button" class="chat-tool" aria-label={'Настройки бота: '+item.title} title="Настройки бота"
              disabled={chat.readOnly} onclick={()=>botEditor.open(item)}><Icon name="settings" size={15}/></button>
            <button type="button" class="chat-tool" aria-label={'Удалить бота: '+item.title} title="Удалить бота"
              disabled={chat.readOnly} onclick={()=>{
                deletingBot = item.id
                void botDelete.open('Убрать «'+item.title+'» из списка ботов? Его чаты и вкладка памяти будут скрыты.')
              }}><Icon name="trash" size={15}/></button>
          </div>
        {:else}
          <p class="hint">Ботов пока нет.</p>
        {/each}
      </div>
    {/if}
    <PanelDivider bind:width minWidth={170} maxWidth={320} label="Ширина списка чатов" />
  </aside>

  <div class="conversation" class:is-empty={empty}>
    {#if bot?.registeredChatId}<p class="hint">Локальный текстовый профиль · можно выбрать цитаты из TXT или Markdown.</p>{/if}
    {#if windowError}<p class="error-banner" role="alert">{windowError}</p>{/if}
    <div class="transcript" data-chat-id={selected.id} role="log" aria-label="Сообщения чата" bind:this={log}>
      <div class="turns">
        {#each selected.messages as item}
          {#if item.role === 'user'}
            <div class="question" data-turn-id={item.turnId}><span class="question-author">Вы</span>{item.content}{@render photos(item.images)}</div>
          {:else}
            <article class="answer">
              {@render responseHeading(item.model,item.skill,item.reasoning)}
              <ChatMarkdown content={item.content}/>
            </article>
          {/if}
        {/each}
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
        {#if bot}<p class="hint">/цель и текст задачи закрепят её в чате. /вспомни и тема найдут фрагменты прежних диалогов бота.</p>{/if}
      </div>
    {/if}
    <div class="composer-wrap">
      {#if bot && selected.goal}
        <details class="partial-reply">
          <summary>Цель чата</summary>
          <p>{selected.goal}</p>
          <button type="button" class="button" disabled={waiting || chat.readOnly} onclick={()=>chat.clearGoal()}>Снять цель</button>
        </details>
      {/if}
      {#if selected.toolLog?.length}
        <details class="partial-reply">
          <summary>Действия с файлами</summary>
          {#each selected.toolLog as item}
            <p>{item.operation} · {item.status==='completed' ? 'Готово' : 'Не выполнено'}</p>
          {/each}
        </details>
      {/if}
      {#if error || chat.error}<p class="error-banner" role="alert">{error || chat.error}</p>{/if}
      {#if chat.memorySearchStatus}<p class="hint" role="status">{chat.memorySearchStatus}</p>{/if}
      {#if chat.memoryError}<p class="error-banner" role="status">{chat.memoryError}</p>{/if}
      {#if selected.lastRun && selected.lastRun.status !== 'running'}
        <p class="error-banner" role="status">{selected.lastRun.status === 'interrupted' ? 'Ответ прерван при выходе. Запрос не повторён.'
          : selected.lastRun.status === 'stopped' ? 'Ответ остановлен.' : selected.lastRun.detail || 'Не удалось получить ответ.'}</p>
        {#if selected.lastRun.partial}<details class="partial-reply">
          <summary>Неполный ответ</summary><ChatMarkdown content={selected.lastRun.partial}/>
        </details>{/if}
      {/if}
      {#if checkpoint}
        <section aria-label="Сохранённая задача">
          {#if checkpoint.reason}<p role="status">{limitReasons[checkpoint.reason]}</p>{/if}
          <p>{checkpoint.message}</p>
          {#each checkpoint.updates as update}<p>{update}</p>{/each}
          {#if checkpoint.answer}<ChatMarkdown content={checkpoint.answer}/>{/if}
        </section>
      {/if}
      {#if saveCall?.status === 'waiting_permission'}
        <section aria-label="Сохранение результата">
          <p>Сохранить текст ответа в хранилище этой задачи? Запрос №{saveCall.request}, попытка {saveCall.attempt}.</p>
          {#if saveCall.decision}
            <button class="button" disabled={submitting || chat.readOnly} onclick={()=>saveResult('resume')}>Продолжить обработку решения</button>
          {:else}
            <button class="button" disabled={submitting || chat.readOnly} onclick={()=>saveResult('approve')}>Разрешить сохранение</button>
            <button class="button" disabled={submitting || chat.readOnly} onclick={()=>saveResult('deny')}>Отклонить сохранение</button>
          {/if}
        </section>
      {:else if saveCall?.status === 'completed'}
        <p role="status">{saveCall.reason ?? 'Результат сохранён в хранилище задачи.'}</p>
      {:else if bot?.registeredChatId && desktop && !task && !waiting && saveParent && !saveCall}
        <button class="button" disabled={submitting || chat.readOnly} onclick={()=>saveResult('request')}>Сохранить результат задачи</button>
      {/if}
      {#if task}
        {#if task[1] === 'recovery'}
          <p role="status">Задача приостановлена. Можно продолжить её с контрольной точки.</p>
          <button class="button" disabled={submitting || chat.readOnly} onclick={()=>recover(true)}>Продолжить задачу</button>
          <button class="button" disabled={submitting || chat.readOnly} onclick={()=>recover(false)}>Отказаться</button>
        {/if}
        <p class="hint" role="status">{task[1] === 'queued' ? 'Задача ожидает слота' : task[1] === 'waiting_permission' ? 'Задача ожидает разрешения' : task[1] === 'approved' ? 'Разрешение получено, задача ожидает слота' : 'Задача'}{task[2] ? ' · Попытка ' + task[2] : ''}</p>
        {#if task[1] === 'running' && task[0] === chat.pending?.runId}
          <form class="composer" onsubmit={submitUpdate}>
            <input aria-label="Дополнение к задаче" maxlength="4000" bind:value={updateText} placeholder="Дополнить задачу после текущего ответа" />
            <button class="button" disabled={submitting || !updateText.trim()}>Добавить</button>
          </form>
        {/if}
      {/if}
      {#if currentDocument}
        <details><summary>Цитаты для отправки · {currentDocument.data.source}</summary>
          {#each currentDocument.data.passages as passage}
            <p>Строка {passage.line}, позиция {passage.column}</p><blockquote>{passage.text}</blockquote>
          {/each}
          <button class="button" type="button" onclick={()=>attachment=undefined}>Убрать документ</button>
        </details>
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
        {#if desktop}<div class="composer-attachment"><AttachmentMenu disabled={disabled} onFiles={addFiles} onDocument={bot?.registeredChatId && !profile.compatible ? addDocument : undefined}/></div>{/if}
        <textarea aria-label="Сообщение" rows="1" maxlength="24000" bind:this={input} readonly={waiting || chat.readOnly}
          placeholder={selected.images.length ? 'Подпись к изображению…' : 'Напишите сообщение…'}
          value={waiting ? '' : selected.draft} onpaste={paste} oninput={e => { selected.draft = e.currentTarget.value; chat.save() }}
          onkeydown={e => {
            if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
              e.preventDefault()
              if (!profile.model) void pickModel()
              else e.currentTarget.form?.requestSubmit()
            }
          }}></textarea>
        {#if waiting}
          <button type="button" class="send" aria-label="Остановить ответ" title="Остановить ответ"
            onclick={() => chat.stop()} disabled={chat.pending?.stopping}>■</button>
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
          {#if bot?.registeredChatId}
            {#if taskSkills && taskSkills.chatId === selected.id}
              <label class="skill-control">
                <Icon name="book" size={16}/><span>{taskSkills.versions.find(s=>s.id===taskSkills?.selected)?.name ?? 'Без навыка'}</span><Icon name="down" size={12}/>
                <select class="skill-picker" aria-label="Навык для одного сообщения" bind:value={taskSkills.selected}>
                  <option value="">Без навыка</option>
                  {#each taskSkills.versions as version}<option value={version.id}>{version.name}</option>{/each}
                </select>
              </label>
            {:else}
              <button class="skill-link" type="button" onclick={openTaskSkills}>Выбрать навык</button>
            {/if}
          {:else if skills.items.length}
            <label class="skill-control">
              <Icon name="book" size={16}/><span aria-hidden="true">{skillLabel}</span><Icon name="down" size={12}/>
              <select class="skill-picker" aria-label="Навык" title={'Навыки: ' + skillLabel}
                value={chosenSkill?.id ?? (selected.skill === 'auto' ? 'auto' : '')}
                onchange={e => { selected.skill = e.currentTarget.value; chat.save() }}>
                <option value="auto">Авто</option><option value="">Без навыка</option>
                {#each skills.items as skill}<option value={skill.id}>{skill.name}</option>{/each}
              </select>
            </label>
          {:else}
            <button type="button" class="skill-link" title="Создать навык" aria-label="Создать навык" onclick={onSkills}><Icon name="book" size={16}/></button>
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
            <div class="context-meter" class:compressing={meter.compressing} aria-live="polite"
              title={'Оценка входа. Резерв ответа: ' + meter.budget.reserve + (meter.known ? '' : '. Фактическое окно модели не задано.')}>
              <span>{meter.compressing ? 'Сжатие…' : meter.compacted ? 'Сжато · Контекст' : 'Контекст'}: ≈{meter.units.toLocaleString('ru-RU')} / {meter.budget.window.toLocaleString('ru-RU')}</span>
              <progress aria-label="Использование окна контекста" max={meter.budget.window} value={Math.min(meter.units,meter.budget.window)}></progress>
              <span class="context-percent">{Math.round(100 * meter.units / meter.budget.window)}%</span>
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

<BotEditor openChat={(owner,id)=>{
  if(!chat.chats.some(c=>c.id===id && c.botId===owner))return false
  choose(id)
  saveRefresh++
  return true
}} {systemPrompt} bind:this={botEditor} save={storeBot} {library} bots={chat.bots} />
<DeleteDialog bind:this={botDelete} heading="Удалить бота?" onDelete={() => chat.removeBot(deletingBot)}/>
<dialog class="model-dialog" bind:this={picker} aria-label="Выбор модели" onclose={() => picking = false}>
  {#if picking}<Models {library} onClose={() => picker.close()}/>{/if}
</dialog>
<div class="entry-context chat-tab-menu" bind:this={tabMenu} popover="auto" role="menu" aria-label="Действия с чатом" tabindex="-1"
  onkeydown={e => { if (e.key === 'Escape') { e.preventDefault(); tabMenu.hidePopover(); menuAnchor.focus() } }}>
  <button type="button" role="menuitem" class="button quiet danger" disabled={chat.readOnly || adding || chat.isRunning(menuId)}
    onclick={() => { tabMenu.hidePopover(); menuAnchor.focus(); askDelete(menuId) }}>Удалить чат</button>
</div>
<dialog bind:this={dialog} aria-label="Удаление диалога">
  <h2>Удалить диалог?</h2>
  <p class="hint">История и черновик этого диалога будут удалены.</p>
  {#if deleteError}<p role="alert">{deleteError}</p>{/if}
  <footer><button class="button" onclick={() => dialog.close()}>Отмена</button>
    <button class="button danger" onclick={confirmDelete}>Удалить</button>
  </footer>
</dialog>
