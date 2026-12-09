<script lang="ts">
  import { tick, type Snippet } from 'svelte'
  import { isTauri } from '@tauri-apps/api/core'
  import Icon from '../lib/WorkspaceIcon.svelte'
  import PanelDivider from '../lib/PanelDivider.svelte'
  import { createDialogues, temperatures, title } from '../lib/dialogues.svelte'
  import { imageRequest } from '../lib/model'
  import { modelId, statusLabels, type ModelLibrary } from '../lib/model-library.svelte'
  import type { BudgetTuning } from '../lib/context-budget'
  import type { BotFields } from '../lib/bot-history'
  import BotEditor from './BotEditor.svelte'
  import type { Skills } from '../lib/skills.svelte'
  import Models from './Models.svelte'
  import ReplyProgress from './ReplyProgress.svelte'
  import ChatMarkdown from '../../../plugins/chat/ChatMarkdown.svelte'
  import AttachmentMenu from '../../../plugins/chat/AttachmentMenu.svelte'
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
  const botTitle = (id: string) => chat.bots.find(item => item.id === id)?.title ?? ''
  const modelState = $derived(library.status(profile))
  const desktop = isTauri()
  const selected = $derived(chat.active)
  const temperature = $derived(temperatures.find(level => level.value === selected.temperature) ?? temperatures[0])
  const temperatureHelp = $derived(temperature.value === undefined
    ? 'Температура не задана. Модель использует свои настройки.'
    : 'Температура ' + temperature.value.toLocaleString('ru-RU') + '. Чем выше уровень, тем разнообразнее ответы.')
  const meter = $derived(chat.contextMeter(systemPrompt))
  const waiting = $derived(chat.pending?.id === selected.id)
  const empty = $derived(!selected.messages.length && !waiting)
  let tabIds = $state<string[]>([])
  const tabs = $derived(chat.chats
    .filter(c => c.id === selected.id || tabIds.includes(c.id))
    .sort((a, b) => tabIds.indexOf(a.id) - tabIds.indexOf(b.id)))
  let query = $state('')
  let width = $state(220)
  let picking = $state(false)
  let adding = $state(false)
  let error = $state('')
  let deleting = $state('')
  let dialog: HTMLDialogElement
  let picker: HTMLDialogElement
  let input = $state<HTMLTextAreaElement>()
  let log: HTMLDivElement
  const visible = $derived(chat.chats.filter(c => {
    if (c.botId !== bot?.id) return false
    if (!c.messages.length && !c.draft && !c.images.length) return false
    return !query || (title(c) + ' ' + c.messages.map(m => m.content).join(' '))
      .toLowerCase().includes(query.trim().toLowerCase())
  }))
  const disabled = $derived(chat.readOnly || adding || !!chat.pending)
  const canSend = $derived(!disabled && !!bot && !!profile.model && (!!selected.draft.trim() || !!selected.images.length))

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
  function recordSelection(previous: string) {
    const next = chat.active.id
    const ids = [...new Set([...tabIds, previous, next])]
    tabIds = ids.filter(id => chat.chats.some(c => c.id === id)).slice(-8)
    void tick().then(() => input?.focus())
  }
  function selectBot(id: string) {
    error = query = ''
    const previous = selected.id
    chat.selectBot(id)
    recordSelection(previous)
  }
  function storeBot(fields: BotFields, id?: string, model?: string, contextWindow?:number, providerWindow?:number,tuning?:BudgetTuning) {
    const previous = selected.id
    chat.storeBot(fields, id, model, contextWindow, providerWindow,tuning)
    query = ''
    if (!id) recordSelection(previous)
  }
  function choose(id?: string) {
    error = query = ''
    const previous = selected.id
    if (id) chat.select(id)
    else chat.create()
    recordSelection(previous)
  }
  function closeTab(id: string) {
    tabIds = tabIds.filter(key => key !== id)
    if (id !== selected.id) return
    const fallback = tabIds.at(-1)
    if (fallback) chat.select(fallback)
    else chat.create()
    void tick().then(() => input?.focus())
  }
  async function pickModel() {
    if (bot?.modelId) return botEditor.open(bot)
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
    void chat.send({...profile}, systemPrompt).then(() => { if (active) input?.focus() })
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
        <div class="chat-tab" class:current={item.id === selected.id}>
          <button type="button" class="chat-tab-select" aria-label={'Вкладка: ' + title(item)} title={botTitle(item.botId) + ' · ' + title(item)} aria-current={item.id === selected.id ? 'page' : undefined}
            onclick={() => choose(item.id)}><small>{botTitle(item.botId)}</small> {title(item)}</button>
          {#if item.id !== selected.id || tabs.length > 1}
            <button type="button" class="chat-tab-close" title="Закрыть вкладку" aria-label={'Закрыть вкладку «' + title(item) + '»'}
              onclick={() => closeTab(item.id)}>×</button>
          {/if}
        </div>
      {/each}
    </nav>
    <button class="chat-tool" type="button" aria-label="Открыть новый диалог" title="Новый диалог"
      disabled={chat.readOnly || adding || !bot} onclick={() => choose()}><Icon name="plus" size={17} /></button>
    {@render tools()}
    <button class="chat-tool chat-settings" type="button" title="Настройки" aria-label="Настройки"
      onclick={onSettings}><Icon name="settings" size={18}/></button>
  </header>
  <aside class="history" aria-label="Список чатов">
    <button class="new-chat" aria-label="Новый диалог" disabled={chat.readOnly || adding || !bot} onclick={() => choose()}>
      <Icon name="plus" size={18} />Новый диалог
    </button>
    {@render navigation(true)}
    <div class="bot-picker">
      <select class="control-field" aria-label="Бот" value={bot?.id ?? ''} onchange={event => selectBot(event.currentTarget.value)}>
        {#if !bot}<option value="">Нет ботов</option>{/if}
        {#each chat.bots as item (item.id)}<option value={item.id}>{item.title}</option>{/each}
      </select>
      <button class="chat-tool" type="button" aria-label="Настройки бота" title="Настройки бота"
        disabled={!bot || chat.readOnly} onclick={() => botEditor.open(bot)}><Icon name="settings" size={16}/></button>
      <button class="chat-tool" type="button" aria-label="Новый бот" title="Новый бот"
        disabled={chat.readOnly} onclick={() => botEditor.open()}><Icon name="plus" size={16}/></button>
    </div>
    <h2 class="history-title">История</h2>
    <label class="history-search"><Icon name="search" size={15}/>
      <input type="search" placeholder="Поиск по чатам" aria-label="Поиск по чатам" bind:value={query} />
    </label>
    <div class="history-list">
      {#each visible as item (item.id)}
        {@const label = title(item)}
        <div class="history-item" class:current={item.id === selected.id}>
          <button class="open-chat" aria-label={label === 'Новый диалог' ? 'Пустой диалог' : label} title={label}
            aria-current={item.id === selected.id ? 'page' : undefined} onclick={() => choose(item.id)}>
            <Icon name="chat" size={15} /><span>{label}</span>
          </button>
          <button class="list-delete" disabled={adding || chat.isRunning(item.id)} aria-label={'Удалить чат «' + label + '»'}
            onclick={() => { deleting = item.id; dialog.showModal() }}><Icon name="trash" size={14}/></button>
        </div>
      {:else}{#if query}<p class="hint">Диалогов не найдено</p>{/if}{/each}
    </div>
    <PanelDivider bind:width minWidth={170} maxWidth={320} label="Ширина списка чатов" />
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
        <h2>{bot ? 'Чем помочь?' : 'Создайте первого бота'}</h2>
      </div>
    {/if}
    <div class="composer-wrap">
      {#if selected.toolLog?.length}
        <details class="partial-reply">
          <summary>Действия с файлами</summary>
          {#each selected.toolLog as item}
            <p>{item.operation} · {item.status==='completed' ? 'Готово' : 'Не выполнено'}</p>
          {/each}
        </details>
      {/if}
      {#if error || chat.error}<p class="error-banner" role="alert">{error || chat.error}</p>{/if}
      {#if selected.lastRun && selected.lastRun.status !== 'running'}
        <p class="error-banner" role="status">{selected.lastRun.status === 'interrupted' ? 'Ответ прерван при выходе. Запрос не повторён.'
          : selected.lastRun.status === 'stopped' ? 'Ответ остановлен.' : selected.lastRun.detail || 'Не удалось получить ответ.'}</p>
        {#if selected.lastRun.partial}<details class="partial-reply">
          <summary>Неполный ответ</summary><ChatMarkdown content={selected.lastRun.partial}/>
        </details>{/if}
      {/if}
      {#if bot}<form class="composer" onsubmit={send}>
        {#if !waiting && selected.images.length}
          <div class="photos">
            {#each selected.images as image (image.id)}
              <Thumbnail {image} request={imageRequest} remove={() => {
                selected.images = selected.images.filter(i => i.id !== image.id); chat.save()
              }}/>
            {/each}
          </div>
        {/if}
        {#if desktop}<div class="composer-attachment"><AttachmentMenu composer disabled={disabled} onFiles={addFiles}/></div>{/if}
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
        <div class="composer-actions">
          {#if profile.model}<span hidden id="active-model-status">{profile.server} · {statusLabels[modelState]}</span>{/if}
          <button class="model-picker" type="button" onclick={pickModel}
            aria-describedby={profile.model ? 'active-model-status' : undefined}
            title={profile.model ? profile.model + ' · ' + profile.server + ' · ' + statusLabels[modelState] : 'Выбрать модель'}>
            {#if profile.model}<i class="model-dot" data-state={modelState} aria-hidden="true"></i>{:else}<Icon name="models" size={16}/>{/if}
            <span>{profile.model || 'Выбрать модель'}</span><Icon name="down" size={14}/>
          </button>
          {#if skills.items.length}
            <div class="skill-control"><Icon name="book" size={16}/>
            <select class="skill-picker" aria-label="Навык" title={skills.items.find(s => s.id === selected.skill)?.name ?? 'Навыки'} value={skills.items.some(s => s.id === selected.skill) ? selected.skill : selected.skill === 'auto' ? 'auto' : ''}
              onchange={e => { selected.skill = e.currentTarget.value; chat.save() }}>
              <option value="auto">Авто</option><option value="">Без навыка</option>
              {#each skills.items as skill}<option value={skill.id}>{skill.name}</option>{/each}
            </select></div>
          {:else}
            <button type="button" class="skill-link" title="Создать навык" aria-label="Создать навык" onclick={onSkills}><Icon name="book" size={16}/></button>
          {/if}
          <label class="temperature">
            <Icon name="temperature" size={16}/>
            <span class="temperature-name">Температура · </span>
            <span>{temperature.value === undefined ? 'Выкл.' : temperature.label}</span>
            <Icon name="down" size={14}/>
            <select aria-label="Температура" title={temperatureHelp} disabled={chat.readOnly}
              value={temperature.value ?? ''} onchange={e => {
                selected.temperature = temperatures[e.currentTarget.selectedIndex].value
                chat.save()
              }}>
              {#each temperatures as level}<option value={level.value ?? ''}>{level.label}</option>{/each}
            </select>
          </label>
          {#if waiting}
            <button type="button" class="send" aria-label="Остановить ответ" title="Остановить ответ"
              onclick={() => chat.stop()} disabled={chat.pending?.stopping}>■</button>
          {:else}
            <button type="submit" class="send" disabled={!canSend} title="Отправить" aria-label="Отправить"><Icon name="send" size={19}/></button>
          {/if}
        </div>
      </form>{/if}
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
  </div>
</section>

{#snippet photos(images?: import('../../../plugins/chat/chat-images').ChatImage[])}
  {#if images?.length}
    <div class="photos">{#each images as image (image.id)}<Thumbnail {image} request={imageRequest}/>{/each}</div>
  {/if}
{/snippet}

<BotEditor bind:this={botEditor} save={storeBot} {library} />
<dialog class="model-dialog" bind:this={picker} aria-label="Выбор модели" onclose={() => picking = false}>
  {#if picking}<Models {library} onClose={() => picker.close()}/>{/if}
</dialog>
<dialog bind:this={dialog} aria-label="Удаление диалога">
  <h2>Удалить диалог?</h2>
  <p class="hint">История и черновик этого диалога будут удалены.</p>
  <footer><button class="button" onclick={() => dialog.close()}>Отмена</button>
    <button class="button danger" onclick={() => { chat.remove(deleting); dialog.close() }}>Удалить</button>
  </footer>
</dialog>
