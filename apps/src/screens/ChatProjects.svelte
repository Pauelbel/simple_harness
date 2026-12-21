<script lang="ts">
  import { tick } from 'svelte'
  import DeleteDialog from '../lib/DeleteDialog.svelte'
  import Icon from '../lib/Icon.svelte'
  import { title, type createDialogues, type Dialogue } from '../lib/dialogues.svelte'
  import type { Project } from '../lib/session-history'

  let { chat, adding, query = $bindable(), openChat, askDelete }: {
    chat: ReturnType<typeof createDialogues>
    adding: boolean
    query: string
    openChat: (select: () => void) => void
    askDelete: (id: string) => void
  } = $props()

  const search = $derived(query.trim().toLocaleLowerCase('ru'))
  const groups = $derived.by(() => {
    const sessions = new Map<string, Dialogue[]>()
    for (const item of chat.chats) {
      const list = sessions.get(item.projectId)
      if (list) list.push(item)
      else sessions.set(item.projectId, [item])
    }
    return chat.projects.map(project => {
      const list = sessions.get(project.id) ?? []
      const matches = !search || project.name.toLocaleLowerCase('ru').includes(search)
      const contains = (text: string) => text.toLocaleLowerCase('ru').includes(search)
      const items = matches ? list : list.filter(c =>
        contains(title(c)) || contains(c.draft) || c.messages.some(m => contains(m.content)))
      return { project, items, matches }
    }).filter(group => group.matches || group.items.length)
  })

  let dialog: HTMLDialogElement
  let field: HTMLInputElement
  let editing = $state('')
  let name = $state('')
  let error = $state('')

  let deleteDialog: DeleteDialog
  let deleting = $state('')
  let destination = $state('')
  const destinations = $derived(chat.projects.filter(p => p.id !== deleting))
  const lastProject = $derived(chat.projects.length === 1)

  function askDeleteProject(project: Project) {
    if (chat.readOnly || adding || lastProject) return
    deleting = project.id
    const target = destinations.find(p => p.id === 'personal') ?? destinations[0]
    destination = target.id
    const count = chat.chats.filter(c => c.projectId === deleting).length
    const targetName = destinations.length === 1 ? 'проект «' + target.name + '»' : 'выбранный проект'
    const form = new Intl.PluralRules('ru').select(count)
    const noun = form === 'one' ? 'сеанс' : form === 'few' ? 'сеанса' : 'сеансов'
    const verb = form === 'one' ? 'перейдёт' : 'перейдут'
    void deleteDialog.open(count
      ? `${count} ${noun} из «${project.name}» ${verb} в ${targetName}. Переписка, черновики и память сохранятся.`
      : `В проекте «${project.name}» нет сеансов.`)
  }
  function confirmDeleteProject() {
    openChat(() => chat.removeProject(deleting, destination))
    deleting = ''
  }
  function projectKey(event: KeyboardEvent, project: Project) {
    if (event.key === 'F2') void edit(project)
    else if (event.key === 'Delete') askDeleteProject(project)
    else return
    event.preventDefault()
  }
  async function edit(project?: Project) {
    if (chat.readOnly || adding) return
    editing = project?.id ?? ''
    name = project?.name ?? ''
    error = ''
    await tick()
    dialog.showModal()
    field.select()
  }
  function submit(event: SubmitEvent) {
    event.preventDefault()
    if (!name.trim() || chat.readOnly || adding) return
    try {
      if (editing) chat.renameProject(editing, name.trim())
      else openChat(() => chat.createProject(name.trim()))
      query = ''
      dialog.close()
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason)
      field.focus()
    }
  }
</script>

<div class="history-title">
  <h2>Проекты</h2>
  <button type="button" class="accent-button" aria-label="Новый проект" title="Новый проект"
    disabled={chat.readOnly || adding} onclick={() => edit()}><Icon name="folder-plus" size={16}/></button>
</div>
<label class="history-search"><Icon name="search" size={15}/>
  <input type="search" placeholder="Поиск по чатам" aria-label="Поиск по чатам" bind:value={query} />
</label>
<div class="history-list">
  {#each groups as { project, items } (project.id)}
    {@const current = project.id === chat.project.id}
    <div role="group" aria-label={project.name}>
      <div class="project-row" class:current>
        <button type="button" class="open-project" aria-label={'Проект «' + project.name + '»'}
          aria-pressed={current} title={project.name} onclick={() => openChat(() => chat.selectProject(project.id))}
          onkeydown={e => projectKey(e, project)}>
          <Icon name="folder" size={16}/><span>{project.name}</span>
        </button>
        <button class="accent-button" type="button" disabled={chat.readOnly || adding}
          aria-label={'Переименовать проект «' + project.name + '»'} title="Переименовать проект (F2)"
          onclick={() => edit(project)}><Icon name="edit" size={14}/></button>
        <button class="list-delete" type="button" disabled={chat.readOnly || adding || lastProject}
          aria-label={'Удалить проект «' + project.name + '»'}
          title={lastProject ? 'Сначала создайте другой проект для переноса сеансов' : 'Удалить проект (Delete)'}
          onclick={() => askDeleteProject(project)}><Icon name="trash" size={14}/></button>
      </div>
      {#if current || search}
        {#each items as item (item.id)}
          {@const label = title(item)}
          <div class="history-item" class:current={item.id === chat.active.id}>
            <button type="button" class="open-chat" aria-label={label === 'Новый сеанс' ? 'Пустой сеанс' : label}
              title={label} aria-current={item.id === chat.active.id ? 'page' : undefined}
              onclick={() => openChat(() => chat.select(item.id))}>
              <Icon name="chat" size={15} /><span>{label}</span>
            </button>
            <button class="list-delete" type="button" disabled={chat.readOnly || adding || chat.isRunning(item.id)}
              aria-label={'Удалить чат «' + label + '»'} title="Удалить чат"
              onclick={() => askDelete(item.id)}><Icon name="trash" size={14}/></button>
          </div>
        {/each}
      {/if}
    </div>
  {:else}
    {#if search}<p class="hint" role="status">Проекты и сеансы не найдены.</p>{/if}
  {/each}
</div>
<dialog class="project-editor" bind:this={dialog} aria-labelledby="project-title">
  <form class="editor" onsubmit={submit}>
    <h2 id="project-title">{editing ? 'Переименовать проект' : 'Новый проект'}</h2>
    <label>Название проекта
      <input class="control-field" bind:this={field} bind:value={name} maxlength="80" required
        placeholder="Например, Ремонт" oninput={() => error = ''}/>
    </label>
    {#if error}<p class="error-banner" role="alert">{error}</p>{/if}
    <footer>
      <button type="button" class="button" onclick={() => dialog.close()}>Отмена</button>
      <button type="submit" class="button primary" disabled={!name.trim() || chat.readOnly || adding}>
        {editing ? 'Сохранить' : 'Создать'}
      </button>
    </footer>
  </form>
</dialog>
<DeleteDialog bind:this={deleteDialog} heading="Удалить проект?" onDelete={confirmDeleteProject}>
  {#if deleting && destinations.length > 1 && chat.chats.some(c => c.projectId === deleting)}
    <label class="workspace-field project-destination">Перенести сеансы в проект
      <select class="control-field" bind:value={destination}>
        {#each destinations as project (project.id)}
          <option value={project.id}>{project.name}</option>
        {/each}
      </select>
    </label>
  {/if}
</DeleteDialog>
