import type { ModelLibrary } from './model-library.svelte'
import { reply, type Answer, type Message, type Profile } from './model'
import type { Memory } from './memory.svelte'
import type { Skills } from './skills.svelte'
import type { ChatImage } from '../../../plugins/chat/chat-images'

type Entry = Message & { images?: ChatImage[]; reasoning?: string; model?: string; skill?: string }
export type Dialogue = {
  id: string
  messages: Entry[]
  draft: string
  images: ChatImage[]
  skill: string
  temperature?: number
}

export const temperatures = [
  { label: 'Отключить', value: undefined },
  { label: 'Низкий', value: 0.2 },
  { label: 'Средний', value: 0.7 },
  { label: 'Высокий', value: 1 },
]
const key = 'simple-harness.dialogues.v1'
const blank = (): Dialogue => ({ id: crypto.randomUUID(), messages: [], draft: '', images: [], skill: 'auto' })
export const title = (chat: Dialogue) => (chat.messages[0]?.content || chat.messages[0]?.images?.[0]?.name ||
  chat.draft || chat.images[0]?.name || 'Новый диалог').replace(/\s+/gu, ' ').trim().slice(0, 68)

function context(chat: Dialogue, prompt: string, instruction: string, memory: string) {
  const prefix = ['Приложение само сохраняет полезные факты после ответа. Не обещай запись и не утверждай, что памяти нет. Статус сохранения показывает приложение.']
  if (memory) prefix.push('Актуальные сведения из общей памяти. В записях «я» и «меня» относятся к пользователю. Используй только уместные факты. Учитывай явные поправки пользователя.\n' + memory)
  if (instruction) prefix.push('Пользователь выбрал инструкцию для этой задачи.\n' + instruction)
  const result: Message[] = []
  let remaining = 48000
  for (const {role, content} of chat.messages.slice(-30).reverse()) {
    remaining -= content.length
    if (remaining < 0) break
    result.unshift({role, content})
  }
  result.unshift({role: 'system', content: prefix.join('\n\n')})
  result.push({role: 'user', content: prompt || 'Опиши изображение.'})
  return result
}

export function createDialogues(memory: Memory, skills: Skills, library: ModelLibrary) {
  const first = blank()
  let chats = $state<Dialogue[]>([first])
  let current = $state(first.id)
  let error = $state('')
  let readOnly = false
  let memoryNotice = $state.raw<{entry: Entry; label: string}>()
  let pending = $state<{ id: string; user: Entry; preview?: Answer }>()
  try {
    const raw = localStorage.getItem(key)
    if (raw) {
      const saved = JSON.parse(raw)
      if (!Array.isArray(saved.chats) || !saved.chats.length || saved.chats.some((entry: Dialogue) =>
        typeof entry?.id !== 'string' || typeof entry.draft !== 'string' || !Array.isArray(entry.images)
        || !Array.isArray(entry.messages) || entry.messages.some(row =>
          !['user','assistant'].includes(row.role) || typeof row.content !== 'string'))) throw Error()
      for (const chat of saved.chats) {
        // Old dialogues stored a frozen copy, which could retain edited or deleted facts.
        delete chat.memory
        if (!temperatures.some(level => level.value === chat.temperature)) delete chat.temperature
      }
      chats = saved.chats
      current = saved.chats.find((chat: Dialogue) => chat.id === saved.current)?.id ?? saved.chats[0].id
    }
  } catch {
    readOnly = true
    error = 'Не удалось прочитать историю. Сохранение приостановлено.'
  }
  const active = $derived(chats.find(chat => chat.id === current) ?? chats[0])

  function save() {
    if (readOnly) return
    try {
      localStorage.setItem(key, JSON.stringify({current, chats}))
      error = ''
    } catch { error = 'Не удалось сохранить чат. Освободите место в истории.' }
  }
  function select(id: string) {
    current = id
    save()
  }
  function create() {
    const unused = chats.find(chat => chat.id !== pending?.id && !chat.messages.length && !chat.draft && !chat.images.length)
    if (unused) return select(unused.id)
    if (chats.length >= 100) { error = 'В истории уже 100 диалогов. Удалите один из них.'; return }
    const chat = blank()
    chats.unshift(chat)
    select(chat.id)
  }
  function remove(id: string) {
    if (id === pending?.id) return
    chats = chats.filter(chat => chat.id !== id)
    if (!chats.length) chats = [blank()]
    if (current === id) current = chats[0].id
    save()
  }
  async function send(profile: Profile) {
    const chat = active
    const prompt = chat.draft.trim()
    if (pending || readOnly || !profile.model || (!prompt && !chat.images.length)) return
    const images = chat.images.slice()
    const temperature = chat.temperature
    const user: Entry = { role: 'user', content: prompt, images }
    const skill = skills.resolve(chat.skill, prompt)
    pending = { id: chat.id, user }
    const turn = pending
    error = ''
    try {
      const facts = await memory.snapshot()
      const result = await library.track(profile, () => reply(profile, context(chat, prompt, skill?.body ?? '', facts), {
        images: images.map(item => item.id), temperature,
        onUpdate(part) { if (pending === turn) turn.preview = part },
      }))
      const answer: Entry = { role: 'assistant', content: result.content, reasoning: result.reasoning,
        model: profile.model, skill: skill?.name }
      const observed = memory.observe(profile, prompt, chat.messages)
      chat.messages = [...chat.messages, user, answer].slice(-240)
      chat.draft = ''
      chat.images = []
      const entry = chat.messages.at(-1)!
      void observed.then(label => {
        if (label) memoryNotice = { entry, label }
      })
      pending = undefined
      save()
    } catch (reason) {
      pending = undefined
      save()
      error = reason instanceof Error ? reason.message : String(reason)
    }
  }

  return {
    get active() { return active },
    get chats() { return chats },
    get memoryNotice() { return memoryNotice },
    get pending() { return pending },
    get error() { return error },
    get readOnly() { return readOnly },
    save, select, create, remove, send,
  }
}
