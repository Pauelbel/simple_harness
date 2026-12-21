<script lang="ts">
  import { tick } from 'svelte'
  import Icon from './Icon.svelte'
  import PanelDivider from '../../apps/src/lib/PanelDivider.svelte'
  import ChatMarkdown from './ChatMarkdown.svelte'
  import { createChatPlugin, type ChatModel, type ChatStorage, type Conversation } from './chat.mjs'

  import type { PluginUI } from '../plugin-ui'
  import AttachmentMenu from './AttachmentMenu.svelte'
  import Thumbnail from './Thumbnail.svelte'
  import { attachImage, maxImages } from './chat-images'

  type Memory = {
    getContext(prompt: string): string | Promise<string>
    observe?(turn: { prompt: string; answer: string }): void | Promise<void>
  }
  let { model, memory, storage, request, view = 'workspace', modelName = '' }: {
    request?: PluginUI['request']
    view?: 'settings' | 'workspace'
    modelName?: string
    model?: ChatModel
    memory?: Memory
    storage?: ChatStorage
  } = $props()
  const scope = $props.id()
  let plugin = $state.raw<ReturnType<typeof createChatPlugin>>()
  let chats = $state<Conversation[]>([])
  let listWidth = $state(176)
  let adding = $state(false)
  let composer = $state<HTMLTextAreaElement>()
  let transcript = $state<HTMLDivElement>()
  async function choose(id: string) {
    if (!plugin) return
    act(() => {
      plugin!.selectConversation(id)
      current = id
      useMemory = false
    })
    await tick()
    composer?.focus()
  }

  function newChat() {
    act(() => { current = plugin!.createConversation(); useMemory = false })
    void tick().then(() => composer?.focus())
  }

  $effect(() => {
    if (selected && transcript) {
      const count = selected.messages.length
      if (count) void tick().then(() => { if (transcript) transcript.scrollTop = transcript.scrollHeight })
    }
  })
  let current = $state('')
  let selected = $derived(chats.find(chat => chat.id === current))
  let useMemory = $state(false)
  let sending = $state(false)
  let error = $state('')
  let deleteDialog = $state<HTMLDialogElement>()!
  let deletion = $state('')

  function message(reason: unknown) {
    return reason instanceof Error ? reason.message : String(reason)
  }

  function refresh() {
    if (!plugin) return
    chats = plugin.listConversations()
    if (!chats.some(chat => chat.id === current)) {
      current = chats.at(-1)?.id ?? ''
      useMemory = false
    }
  }

  function act(doIt: () => void) {
    error = ''
    try {
      doIt()
      refresh()
    } catch (reason) { error = message(reason) }
  }

  function initialize() {
    try {
      plugin = createChatPlugin({
        storage: storage ?? globalThis.localStorage,
        model: request => {
          if (!model) throw Error('Подключи и выбери модель для ответа.')
          return model(request)
        },
      })
      current = plugin.selectedConversation()
      refresh()
    } catch (reason) { error = message(reason) }
  }
  initialize()

  function editDraft(text: string) {
    if (!selected || !plugin) return
    selected.draft = text
    try {
      plugin.saveDraft(selected.id, text)
      error = ''
    } catch (reason) { error = message(reason) }
  }

  function requestDelete(id: string) {
    deletion = id
    deleteDialog.showModal()
  }

  function confirmDelete(event: SubmitEvent) {
    event.preventDefault()
    const item = deletion
    if (!item || !plugin) return
    act(() => {
      plugin?.deleteConversation(item)
      deleteDialog.close()
      deletion = ''
    })
  }

  let attachments = $derived(selected?.draftImages ?? [])
  let canSend = $derived(!adding && !sending && !!selected && (!!selected.draft.trim() || !!attachments.length) && !!model)

  async function addFiles(files: File[]) {
    if (!request || !selected || !plugin || adding || sending || !files.length) return
    if (files.length + attachments.length > maxImages) {
      error = 'Можно прикрепить до четырёх изображений.'
      return
    }
    const id = selected.id
    adding = true
    error = ''
    try {
      const photos = [...(plugin.getConversation(id).draftImages ?? [])]
      for (const file of files) photos.push(await attachImage(file, request))
      plugin.setImages(id, photos)
      refresh()
    } catch (reason) { error = message(reason) }
    finally { adding = false }
  }

  function removePhoto(id: string) {
    if (adding || sending || !selected) return
    act(() => plugin?.setImages(current, attachments.filter(photo => photo.id !== id)))
  }

  function paste(event: ClipboardEvent) {
    const files = Array.from(event.clipboardData?.files ?? [])
    if (!files.length || !request) return
    event.preventDefault()
    void addFiles(files)
  }

  async function send(event: SubmitEvent) {
    event.preventDefault()
    if (!plugin || !selected || !canSend) return
    const id = selected.id
    const prompt = selected.draft
    const chosenMemory = useMemory && !attachments.length ? memory : undefined
    const memoryActive = () => chosenMemory === memory && useMemory && current === id
    sending = true
    error = ''
    try {
      const context = await chosenMemory?.getContext(prompt)
      const answer = await plugin.reply(id, prompt, { context: memoryActive() ? context : undefined })
      refresh()
      if (chosenMemory && memoryActive()) {
        try { await chosenMemory.observe?.({ prompt, answer }) }
        catch { /* Memory is optional; the reply was already saved. */ }
      }
    } catch (reason) { error = message(reason) }
    finally { sending = false }
  }

  function title(chat: Conversation, index: number) {
    return (chat.messages.find(item => item.role === 'user')?.content ?? chat.draft)
      .replace(/\s+/gu, ' ').trim().slice(0, 54) || ('Чат ' + (index + 1))
  }
</script>

{#if view === 'settings'}
  <section class="settings-card" aria-labelledby={scope + '-settings-title'}>
    <h2 id={scope + '-settings-title'}>Чат</h2>
    <p>Модель для ответов выбирается в разделе «Модели». История и черновики хранятся на этом компьютере.</p>
    <p>Чтобы использовать сохранённые факты, подключите «Память» и отметьте «Использовать память» в диалоге.</p>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </section>
{:else}
<section class="chat" aria-label="Чат с моделью" style:--list-width={listWidth + 'px'}>
  <aside class="folder-panel" aria-label="Список чатов">
    <div class="panel-heading">
      <h2>Чаты</h2>
      <button class="accent-button" type="button" title="Новый чат" aria-label="Новый диалог"
        disabled={!plugin} onclick={newChat}><Icon name="plus" size={18} /></button>
    </div>
    <div class="folder-list">
      {#each chats as chat, index (chat.id)}
        {@const label = title(chat, index)}
        <div class="note-row list-item-with-action" class:active={current === chat.id}>
          <button class="folder-root" title={label} aria-current={current === chat.id ? 'true' : undefined}
            onclick={() => choose(chat.id)}><Icon name="chat" size={17} /><span>{label}</span></button>
          <button class="list-delete" type="button" title="Удалить чат" aria-label={'Удалить чат «' + label + '»'}
            disabled={sending} onclick={() => requestDelete(chat.id)}><Icon name="trash" size={14} /></button>
        </div>
      {/each}
    </div>
    <PanelDivider bind:width={listWidth} minWidth={112} maxWidth={320} label="Ширина списка чатов" />
  </aside>
  <div class="chat-content">
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if selected}
      <div class="transcript" role="log" aria-label="Сообщения чата" bind:this={transcript}>
        {#each selected.messages as item}
          {#if item.role === 'user'}
            <div class="question">{item.content}
              {#if item.images?.length && request}
                <div class="attachments">{#each item.images as image (image.id)}<Thumbnail {image} {request}/>{/each}</div>
              {/if}
            </div>
          {:else}
            <div class="answer"><ChatMarkdown content={item.content} /></div>
          {/if}
        {/each}
      </div>
      {#if !model}<p role="status">Чтобы получить ответ, выбери модель в настройках «Модели». Историю можно открыть без неё.</p>{/if}
      <form class="message-box" onsubmit={send}>
        {#if request && attachments.length}
          <div class="attachments">{#each attachments as image (image.id)}<Thumbnail {image} {request} remove={()=>removePhoto(image.id)}/>{/each}</div>
        {/if}
        <textarea aria-label="Сообщение" onpaste={paste} placeholder={attachments.length?'Подпись к изображению (необязательно)':'Напишите сообщение…'} bind:this={composer}
          title="Enter отправляет сообщение, Shift + Enter переносит строку" value={selected.draft} maxlength="24000" rows="3"
          onkeydown={event => {
            if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
              event.preventDefault()
              event.currentTarget.form?.requestSubmit()
            }
          }} oninput={event => editDraft(event.currentTarget.value)}></textarea>
        <div class="topline">
          {#if request}<AttachmentMenu disabled={adding || sending} onFiles={addFiles}/>{/if}
          {#if modelName}<span class="model-name" title={modelName}>{modelName}</span>{/if}
          {#if memory}
            <label class="memory-check" title="Добавлять подходящие факты к запросу и запоминать новые факты из беседы">
              <input type="checkbox" bind:checked={useMemory} /> Использовать память
            </label>
          {/if}
          <button class="button primary send" type="submit" title="Отправить сообщение" aria-label="Отправить"
            disabled={!canSend}>{#if sending}Жду ответ…{:else}<Icon name="send" size={16} />{/if}</button>
        </div>
      </form>
    {:else}
      <div class="empty"><button class="button" disabled={!plugin} onclick={newChat}><Icon name="plus" size={15} /> Новый чат</button></div>
    {/if}
  </div>
</section>
<dialog bind:this={deleteDialog} aria-labelledby={scope + '-delete-title'}>
  <form class="compose" onsubmit={confirmDelete}>
    <h2 id={scope + '-delete-title'}>Удалить диалог?</h2>
    <p>Сообщения и черновик этого диалога будут удалены.</p>
    <div class="topline">
      <button class="button delete" type="submit">Удалить</button>
      <button class="button" type="button" onclick={() => deleteDialog.close()}>Отмена</button>
    </div>
  </form>
</dialog>
{/if}

<style>
  .compose { display: grid; gap: .55rem; }
  .topline { display: flex; align-items: center; flex-wrap: wrap; gap: .55rem; }
  textarea {
    min-width: 0;
    max-width: 100%;
    padding: .3rem .45rem;
    color: var(--text);
    background: var(--surface-2);
    border: 1px solid var(--field-border);
    border-radius: var(--control-radius);
    font: inherit;
  }
  textarea { resize: vertical; }
  h2, p { margin: 0; }
  h2 { font-size: 15px; }
  p { color: var(--muted); font-size: 13px; overflow-wrap: anywhere; }
  .error, .delete:hover { color: var(--danger); }
  .memory-check { display: flex; gap: .35rem; align-items: center; }
  .chat { display:grid; grid-template-columns:var(--list-width) minmax(0,1fr); min-height:0; height:100%; }
  .attachments {display:flex; gap:6px; overflow:auto; max-width:100%; padding:4px 0; white-space:normal;}
  .message-box {min-width:0;}
  .message-box textarea::placeholder {color:var(--muted);opacity:1;}
  .panel-heading h2 { font-size:12px; font-weight:600; }
  .chat-content { min-width:0; min-height:0; display:flex; flex-direction:column; gap:8px; padding:10px 14px; }
  .empty { display:grid; place-items:center; flex:1; }
  .transcript { flex:1; min-height:0; overflow:auto; padding:4px 6px; font-size:14px; overflow-wrap:anywhere; }
  .question { white-space:pre-wrap; background:var(--surface-2); border-radius:8px; width:fit-content; max-width:85%; margin:6px 0 14px auto; padding:8px 12px; }
  .answer { margin-bottom:18px; --chat-text-zoom:0px; }
  .message-box { border:1px solid var(--field-border); border-radius:var(--field-radius); background:var(--surface); padding:7px 9px; }
  .message-box textarea { width:100%; border:0; background:transparent; resize:none; font-size:14px; }
  .message-box:focus-within { border-color:var(--accent); }
  .message-box textarea:focus-visible { outline:none; }
  .message-box:has(textarea:focus-visible) { box-shadow:0 0 0 1px var(--accent); }
  .message-box .topline { font-size:12px; color:var(--muted); }
  .topline .model-name { max-width:40%; white-space:nowrap; text-overflow:ellipsis; overflow:hidden; }
  .send { margin-left:auto; padding:4px 7px; }
  dialog { max-width: min(28rem, calc(100vw - 2rem)); color: var(--text); background: var(--surface-2); border: 1px solid var(--field-border); }
</style>
