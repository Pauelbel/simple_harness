import { SvelteMap } from 'svelte/reactivity'
import type { ModelLibrary } from './model-library.svelte'
import { reply, type Answer, type Message, type Profile } from './model'
import type { Skills } from './skills.svelte'
import type { ChatImage } from '../../../plugins/chat/chat-images'
import { historyKey, projectName, readHistory, type Project } from './session-history'
import { budgetFor, displayedUnits, estimate, inputUnits, memoryPreamble, prepareContext, type Summary } from './context-budget'
import { createMemory, type Memory } from './memory.svelte'

type Entry = Message & { images?: ChatImage[]; reasoning?: string; model?: string; skill?: string }
export type Dialogue = {
  id: string
  projectId: string
  messages: Entry[]
  draft: string
  images: ChatImage[]
  skill: string
  temperature?: number
  summary?: Summary
  lastRun?: { status:'running'|'failed'|'stopped'|'interrupted'; detail?:string; partial?:string }
}

export const temperatures = [
  { label: 'Как у модели', value: undefined },
  { label: 'Низкая', value: 0.2 },
  { label: 'Средняя', value: 0.7 },
  { label: 'Высокая', value: 1 },
]
const blank = (projectId: string): Dialogue => ({
  id: crypto.randomUUID(), projectId, messages: [], draft: '', images: [], skill: 'auto',
})
export const title = (chat: Dialogue) => (chat.messages[0]?.content || chat.messages[0]?.images?.[0]?.name ||
  chat.draft || chat.images[0]?.name || 'Новый сеанс').replace(/\s+/gu, ' ').trim().slice(0, 68)

function instructions(systemPrompt: string, instruction?: string) {
  return instruction ? systemPrompt + '\n\nПользователь выбрал инструкцию для этой задачи.\n' + instruction : systemPrompt
}

// Add whole facts only, preferring the current session when space is short.
function memoryText(personal: string[], common: string[], limit: number) {
  const seen = new Set<string>()
  let text = ''
  for (const [label, entries] of [['Сеанс', personal], ['Общая память', common]] as const) {
    for (const entry of entries) {
      if (seen.has(entry)) continue
      const line = (text ? '\n' : '') + label + ' · ' + entry
      const size = estimate(line)
      if (size > limit) continue
      text += line
      limit -= size
      seen.add(entry)
    }
  }
  return text
}

export function createDialogues(skills: Skills, library: ModelLibrary, shared: Memory) {
  const placeholder = blank('')
  let projects = $state<Project[]>([])
  let chats = $state<Dialogue[]>([])
  let current = $state('')
  let error = $state('')
  let unsaved = $state(false)
  let draftTimer: ReturnType<typeof setTimeout> | undefined
  let readOnly = false
  type Turn = { id:string; user:Entry; preview?:Answer; stopping?:boolean; compressing?:boolean; compacted?:boolean; units?:number; controller:AbortController }
  const running = new SvelteMap<string, Turn>()
  const inputs = new SvelteMap<string, {units:number;compacted:boolean; notice?:string}>()
  const memories = new Map<string,Memory>()

  function save() {
    if (readOnly) return false
    // Every history write includes the latest draft, even when another session finishes.
    clearTimeout(draftTimer)
    draftTimer = undefined
    try {
      localStorage.setItem(historyKey, JSON.stringify({current, chats, projects}))
      unsaved = false
      error = ''
      return true
    } catch {
      unsaved = true
      error = 'История не сохранена. Освободите место и повторите сохранение перед выходом.'
      return false
    }
  }

  function updateDraft(value: string) {
    if (readOnly || !current || running.has(current)) return
    active.draft = value
    clearTimeout(draftTimer)
    draftTimer = setTimeout(save, 250)
  }

  function flush() {
    return (draftTimer === undefined && !unsaved) || save()
  }

  try {
    const saved = readHistory(localStorage)
    if (!saved.chats.length) saved.chats.push(blank(saved.projects[0].id))
    current = saved.chats.find(c => c.id === saved.current)?.id ?? saved.chats[0].id
    projects = saved.projects
    chats = saved.chats
    if (localStorage.getItem(historyKey) === null) save()
  } catch {
    readOnly = true
    error = 'Не удалось прочитать историю. Сохранение приостановлено.'
  }
  const active = $derived(chats.find(chat => chat.id === current) ?? placeholder)
  const project = $derived(projects.find(item => item.id === active.projectId) ?? {id:'',name:''})

  function sessionMemory(chat: Dialogue) {
    const existing = memories.get(chat.id)
    if (existing) return existing
    const memory = createMemory(chat.id || 'unavailable')
    memories.set(chat.id, memory)
    return memory
  }
  const memory = $derived(sessionMemory(active))

  function select(id: string) {
    if (readOnly || !chats.some(chat => chat.id === id)) return
    const previous = current
    current = id
    if (!save()) current = previous
  }
  function create(projectId = active.projectId) {
    if (readOnly || !projects.some(item=>item.id===projectId)) return
    const next = blank(projectId)
    const previous = current
    chats.unshift(next)
    current = next.id
    if (!save()) { chats.shift(); current = previous }
  }
  function selectProject(id: string) {
    if (project.id === id) return
    const first = chats.find(chat => chat.projectId === id)
    if (first) select(first.id)
    else create(id)
  }
  function createProject(value: string) {
    if (readOnly) throw Error(error)
    const item = {id:crypto.randomUUID(), name:projectName(value, projects)}
    const first = blank(item.id)
    const previous = current
    projects.unshift(item)
    chats.unshift(first)
    current = first.id
    if (!save()) {
      projects.shift()
      chats.shift()
      current = previous
      throw Error(error)
    }
  }
  function renameProject(id: string, value: string) {
    const item = projects.find(p => p.id === id)
    if (!item || readOnly) throw Error('Проект недоступен.')
    const previous = item.name
    item.name = projectName(value, projects, id)
    if (!save()) { item.name = previous; throw Error(error) }
  }
  function removeProject(id: string, destination: string) {
    if (readOnly || !projects.some(p => p.id === id)) throw Error('Проект недоступен.')
    if (id === destination || !projects.some(p => p.id === destination)) {
      throw Error('Выберите другой проект для переноса сеансов.')
    }
    const previous = projects
    const moving = chats.filter(chat => chat.projectId === id)
    // In-flight replies keep references to these sessions. Only change their owner.
    for (const chat of moving) chat.projectId = destination
    projects = projects.filter(p => p.id !== id)
    if (!save()) {
      projects = previous
      for (const chat of moving) chat.projectId = id
      throw Error(error)
    }
  }
  function remove(id: string) {
    if (running.has(id) || readOnly) return false
    const removed = chats.find(chat => chat.id === id)
    if (!removed) return false
    const previous = {chats, current}
    chats = chats.filter(chat => chat.id !== id)
    if (current === id) {
      const first = chats.find(chat => chat.projectId === removed.projectId) ?? blank(removed.projectId)
      if (!chats.some(chat => chat.id === first.id)) chats.unshift(first)
      current = first.id
    }
    if (!save()) {
      chats = previous.chats
      current = previous.current
      return false
    }
    inputs.delete(id)
    memories.delete(id)
    return true
  }
  function stop() {
    const turn = running.get(active.id)
    if (!turn || turn.stopping) return
    running.set(active.id, {...turn, stopping:true})
    turn.controller.abort()
  }

  let generation = 0
  async function reloadMemory() {
    generation++
    inputs.clear()
    const currentMemory = memory
    memories.clear()
    memories.set(active.id, currentMemory)
    await Promise.all([shared.reload(), currentMemory.reload()])
  }
  const budget = budgetFor()
  async function send(profile: Profile, systemPrompt: string) {
    const chat = active
    const local = memory
    const folder = generation
    const prompt = chat.draft.trim()
    if (running.has(chat.id) || readOnly || !current || !profile.model || (!prompt && !chat.images.length)) return
    const images = chat.images.slice()
    const user: Entry = { role: 'user', content: prompt, images }
    const skill = skills.resolve(chat.skill, prompt)
    const controller = new AbortController()
    const runId = crypto.randomUUID()
    const previous = chat.lastRun
    chat.lastRun = {status:'running'}
    if (!save()) { chat.lastRun = previous; return }
    running.set(chat.id, {id:chat.id,user,controller})
    let completed = false
    const history = chat.messages.slice()
    try {
      const before = chat.summary
      const system = instructions(systemPrompt,skill?.body)
      const mandatory = inputUnits([{role:'system',content:system},{role:'user',content:prompt || 'Опиши изображение.'}],images.length)
      const [personal, common] = await Promise.all([local.snapshot(), shared.snapshot()])
      controller.signal.throwIfAborted()
      const facts = memoryText(personal, common, Math.min(budget.memoryLimit,budget.maximum-mandatory-estimate(memoryPreamble)-2))
      const prepared = await prepareContext({history:chat.messages, summary:before,
        instructions:system, prompt, budget, images:images.length, memory:facts,
        summarize:async(messages,maxTokens) => {
          const turn = running.get(chat.id)!
          running.set(chat.id,{...turn,compressing:true})
          controller.signal.throwIfAborted()
          const answer = await reply(profile,messages,{maxTokens, signal:controller.signal,
            runId:crypto.randomUUID(), onUpdate:()=>{}})
          return answer.content
        },
      })
      controller.signal.throwIfAborted()
      if (folder !== generation) throw Error('Папка памяти изменилась. Отправьте сообщение ещё раз.')
      const compacted = prepared.summary !== before && !!prepared.summary
      if (compacted) {
        chat.summary = prepared.summary
        if (!save()) { chat.summary = before; throw Error('Не удалось сохранить выжимку. История не изменена.') }
      }
      inputs.set(chat.id,{units:prepared.units,compacted})
      running.set(chat.id,{...running.get(chat.id)!,compressing:false,compacted,units:prepared.units})
      const result = await library.track(profile, () => reply(profile, prepared.messages, {
        runId, maxTokens:budget.reserve, signal:controller.signal, images:images.map(item => item.id), temperature:chat.temperature,
        onUpdate(part) {
          const turn = running.get(chat.id)
          if (turn && !controller.signal.aborted) running.set(chat.id, {...turn, preview:part})
        },
      }), controller.signal)
      const answer: Entry = { role:'assistant', content:result.content, reasoning:result.reasoning,
        model:profile.model, skill:skill?.name }
      chat.messages = [...chat.messages, user, answer]
      chat.draft = ''
      chat.images = []
      delete chat.lastRun
      completed = true
    } catch (reason) {
      chat.lastRun = {
        status:controller.signal.aborted ? 'stopped' : 'failed',
        detail:controller.signal.aborted ? undefined : reason instanceof Error ? reason.message : String(reason),
        partial:running.get(chat.id)?.preview?.content.slice(0,24000),
      }
    } finally {
      running.delete(chat.id)
      if (save() && completed && folder === generation) {
        const all = prompt.match(/^запомни для всех(?: сеансов)?[\s,:—-]+(.+)$/iu)
        const last = inputs.get(chat.id)
        const learned = all ? shared.observe(profile, 'Запомни: ' + all[1], []) : local.observe(profile, prompt, history)
        void learned.then(updated => {
          if (updated && last && inputs.get(chat.id) === last) {
            inputs.set(chat.id, {...last, notice:all ? 'Общая память обновлена' : 'Память сеанса обновлена'})
          }
        })
      }
    }
  }

  return {
    get active() { return active },
    get project() { return project },
    get projects() { return projects },
    get chats() { return chats },
    get memory() { return memory },
    get pending() { return running.get(active.id) },
    get hasActive() { return !!current },
    contextMeter(systemPrompt:string) {
      if (!current) return
      const turn = running.get(active.id)
      const last = inputs.get(active.id)
      const skill = skills.resolve(active.skill,active.draft.trim())
      const units = displayedUnits({history:active.messages, summary:active.summary,
        instructions:instructions(systemPrompt,skill?.body), prompt:active.draft.trim(), budget, images:active.images.length,
        memory:memoryText(memory.lines(), shared.lines(), budget.memoryLimit)})
      const hasDraft = !!active.draft || active.images.length > 0
      return {budget, known:false, attachments:active.images.length,
        units:turn?.units ?? (!hasDraft && last ? last.units : units),
        compressing:turn?.compressing, compacted:!hasDraft && last?.compacted}
    },
    isRunning: (id:string) => running.has(id),
    get error() { return error },
    get memoryError() { return memory.error || shared.error },
    get memoryNotice() { return inputs.get(active.id)?.notice },
    get readOnly() { return readOnly },
    get unsaved() { return unsaved },
    get memoryBusy() { return shared.saving || shared.analyzing || [...memories.values()].some(m => m.saving || m.analyzing) },
    reloadMemory, updateDraft, flush, save, select, selectProject, createProject, renameProject, removeProject,
    create, remove, send, stop,
  }
}
