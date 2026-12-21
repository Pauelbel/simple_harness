import { invoke, isTauri } from '@tauri-apps/api/core'
import { secret, directive, fingerprintText } from '../../../plugins/memory/memory'
import { reply, type Message, type Profile } from './model'
import { canLearn, directName, instruction, parseFacts, recentContext, requestedNote } from './memory-facts'

export const sections = [
  { id: 'user', name: 'Обо мне', limit: 1375, hint: 'Предпочтения, привычки и стиль общения' },
  { id: 'memory', name: 'Договорённости', limit: 2200, hint: 'Рабочая среда и постоянные договорённости' },
] as const
export type Target = typeof sections[number]['id']
export type MemoryRoot = { path: string; custom: boolean }
export async function getMemoryRoot(): Promise<MemoryRoot> {
  return isTauri() ? invoke('get_memory_root') : {path: 'Документы/Simple Harness/notes/.memory', custom:false}
}

export function createMemory(session?: string) {
  const key = (id: Target) => 'simple-harness.memory.' + (session ? 'session.' + session + '.' : '') + id
  let root = ''
  let docs = $state({user:'', memory:''})
  let error = $state('')
  let loaded = $state(false)
  let saving = $state(false)
  let analyzing = $state(0)
  let revision = 0
  let pending = Promise.resolve()
  const entries = (id: Target) => docs[id].split(/\r?\n(?:§|[ \t]*)\r?\n/u).map(s => s.trim()).filter(Boolean)

  async function reload() {
    if (saving) return
    const version = ++revision
    try {
      const {path} = await getMemoryRoot()
      const read = async (target: Target) => isTauri()
        ? invoke<string>('read_memory', {target, session, root:path})
        : localStorage.getItem(key(target)) ?? ''
      const [user, memory] = await Promise.all([read('user'), read('memory')])
      if (version !== revision) return
      root = path
      docs = {user, memory}
      loaded = true
      error = ''
    } catch (reason) {
      if (version === revision) {
        loaded = false
        docs = {user:'',memory:''}
        error = 'Не удалось прочитать память. ' + String(reason)
      }
    }
  }
  const ready = reload()

  function entrySlot(target: Target, previous: string) {
    const items = entries(target)
    const index = previous ? items.indexOf(previous) : items.length
    // Reserve the entry's place so separators count exactly as they will on disk.
    if (index >= 0) items[index] = ''
    const limit = sections.find(s => s.id === target)!.limit
    const capacity = limit - Array.from(items.join('\n\n')).length
    return { items, index, capacity }
  }

  async function change(target: Target, previous: string, value: string) {
    if (!loaded || saving) throw Error('Дождитесь окончания записи.')
    const text = value.trim()
    if (text === previous) return false
    if (text && (text.includes('§') || secret.test(text) || directive.test(text))) {
      throw Error('Уберите из записи служебные команды, секреты и символ §.')
    }
    if (/\n[ \t]*\r?\n/u.test(text)) throw Error('Для каждого абзаца добавьте отдельную запись.')
    const { items, index, capacity } = entrySlot(target, previous)
    if (index < 0) throw Error('Эта запись уже изменилась.')
    if (text && items.some((item, i) => i !== index && fingerprintText(item) === fingerprintText(text))) {
      if (previous) throw Error('Такая запись уже есть.')
      return false
    }
    if (text && Array.from(text).length > capacity) {
      throw Error('В этом разделе мало места. Сократите запись или удалите устаревшие сведения.')
    }
    if (text) items[index] = text
    else items.splice(index, 1)
    const content = items.join('\n\n')
    saving = true
    revision++
    try {
      if (isTauri()) await invoke('write_memory', {target, session, root, previous:docs[target], content})
      else {
        if ((localStorage.getItem(key(target)) ?? '') !== docs[target]) throw Error('Память изменилась. Обновите раздел.')
        localStorage.setItem(key(target), content)
      }
      docs[target] = content
      error = ''
      return true
    } finally { saving = false }
  }

  function lines() {
    if (!loaded) return []
    return sections.flatMap(({id}) => entries(id).filter(text => !secret.test(text) && !directive.test(text)))
  }

  async function learn(profile: Profile, prompt: string, context: Message[]) {
    await ready
    if (!loaded) throw Error('Не удалось прочитать память.')
    const name = directName(prompt)
    if (name) {
      const previous = entries('user').find(text => /^(меня|пользователя) зовут [\p{L}'’-]+[.!]?$/iu.test(text))
      return change('user', previous ?? '', name)
    }
    const note = requestedNote(prompt)
    if (note) return change('memory', '', note)
    // Shared entries require explicit text. Never send another session's history to extraction.
    if (!session) throw Error('Укажите текст после «Запомни для всех» или добавьте запись в общей памяти.')
    const version = revision
    const current = (id: Target) => entries(id).filter(text => !secret.test(text) && !directive.test(text))
    const data = { message: prompt, context, user: current('user'), memory: current('memory') }
    const { content } = await reply(profile, [
      {role: 'system', content: instruction},
      {role: 'user', content: JSON.stringify(data)},
    ])
    // A manual edit made during extraction takes precedence over the old snapshot.
    if (version !== revision) return false
    const facts = parseFacts(content, prompt)
    if (!facts.length && /^(запомни|remember)(?:[\s,:]|$)/iu.test(prompt)) {
      throw Error('Модель не выделила факт. Добавьте запись вручную или уточните сообщение.')
    }
    let updated = false
    for (const {target, previous, text} of facts) {
      if (previous && !data[target].includes(previous)) continue
      if (previous && !entries(target).includes(previous)) continue
      if (await change(target, previous, text)) updated = true
    }
    return updated
  }

  function observe(profile: Profile, prompt: string, history: readonly Message[]) {
    if (!canLearn(prompt)) return Promise.resolve(false)
    const context = recentContext(history)
    const relevant = /^(?:запомни|забудь|удали из памяти|remember|forget|отвечай|мой |моя |моё |у нас |я |теперь я |предпочитаю|мне нравится)/iu
    if (session && !directName(prompt) && !requestedNote(prompt) && !relevant.test(prompt) &&
        !context.at(-1)?.content.trimEnd().endsWith('?')) return Promise.resolve(false)
    analyzing++
    const task = pending.then(async () => {
      const updated = await learn(profile, prompt, context)
      if (loaded) error = ''
      return updated
    }).catch(reason => {
      error = 'Память не обновилась. ' + (reason instanceof Error ? reason.message : String(reason))
      return false
    })
    pending = task.then(() => { analyzing-- })
    return task
  }

  return {
    entries, change, observe, reload,
    lines, snapshot: async () => {
      await ready
      await pending
      await reload()
      return lines()
    },
    size: (id: Target) => Array.from(docs[id]).length,
    capacity: (target: Target, previous: string) => entrySlot(target, previous).capacity,
    get error() { return error },
    get analyzing() { return analyzing > 0 },
    get busy() { return saving || !loaded },
    get saving() { return saving },
  }
}

export type Memory = ReturnType<typeof createMemory>
