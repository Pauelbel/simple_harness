import { invoke, isTauri } from '@tauri-apps/api/core'
import { secret, directive, fingerprintText } from '../../../plugins/memory/memory'
import { reply, type Message, type Profile } from './model'
import { canLearn, directName, instruction, parseFacts, recentContext } from './memory-facts'

export const sections = [
  { id: 'user', name: 'Обо мне', limit: 1375, hint: 'Предпочтения, привычки и стиль общения' },
  { id: 'memory', name: 'Память агента', limit: 2200, hint: 'Рабочая среда и постоянные договорённости' },
] as const
export type Target = typeof sections[number]['id']
const separator = '\n§\n'
const key = (id: Target) => 'simple-harness.memory.' + id

async function read(target: Target) {
  return isTauri() ? invoke<string>('read_memory', { target }) : localStorage.getItem(key(target)) ?? ''
}

export function createMemory() {
  let docs = $state({ user: '', memory: '' })
  let error = $state('')
  let loaded = $state(false)
  let revision = 0
  let saving = $state(false)
  let analyzing = $state(0)
  const entries = (id: Target) => docs[id].split(separator).map(s => s.trim()).filter(Boolean)
  async function reload() {
    const version = revision
    try {
      const [user, memory] = await Promise.all([read('user'), read('memory')])
      if (version !== revision) return
      docs = { user, memory }
      loaded = true
      error = ''
    } catch { error = 'Не удалось прочитать память.' }
  }
  const ready = reload()

  async function change(target: Target, previous: string, value: string) {
    if (!loaded || saving) throw Error('Дождитесь окончания записи.')
    const text = value.trim()
    if (text === previous) return false
    if (text && (text.includes('§') || secret.test(text) || directive.test(text))) {
      throw Error('Уберите из записи служебные команды, секреты и символ §.')
    }
    const items = entries(target)
    const index = previous ? items.indexOf(previous) : items.length
    if (index < 0) throw Error('Эта запись уже изменилась.')
    if (text && items.some((item, i) => i !== index && fingerprintText(item) === fingerprintText(text))) return false
    items.splice(index, previous ? 1 : 0, ...(text ? [text] : []))
    const content = items.join(separator)
    if (Array.from(content).length > sections.find(s => s.id === target)!.limit) {
      throw Error('В этом разделе мало места. Сократите запись или удалите устаревшие сведения.')
    }
    saving = true
    revision++
    try {
      if (isTauri()) await invoke('write_memory', {target, previous: docs[target], content})
      else localStorage.setItem(key(target), content)
      docs[target] = content
      error = ''
      return true
    } finally { saving = false }
  }

  async function snapshot() {
    await ready
    return sections.flatMap(({id, name, limit}) => {
      const facts = entries(id).filter(text => !secret.test(text) && !directive.test(text))
      return facts.length ? [name + '\n' + Array.from(facts.join('\n')).slice(0, limit).join('')] : []
    }).join('\n\n')
  }

  async function learn(profile: Profile, prompt: string, context: Message[]) {
    await ready
    if (!loaded) throw Error('Не удалось прочитать память.')
    const name = directName(prompt)
    if (name) {
      const previous = entries('user').find(text => /^(меня|пользователя) зовут [\p{L}'’-]+[.!]?$/iu.test(text))
      return change('user', previous ?? '', name)
    }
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

  let pending = Promise.resolve()
  function observe(profile: Profile, prompt: string, history: readonly Message[]) {
    if (!canLearn(prompt)) return Promise.resolve('')
    const context = recentContext(history)
    analyzing++
    const task = pending.then(async () => {
      const updated = await learn(profile, prompt, context)
      if (loaded) error = ''
      return updated ? 'Память обновлена' : ''
    }).catch(reason => {
      error = 'Память не обновилась. ' + (reason instanceof Error ? reason.message : String(reason))
      return 'Память не обновилась'
    })
    pending = task.then(() => { analyzing-- })
    return task
  }

  return {
    entries, change, observe, reload,
    snapshot: async () => { await pending; return snapshot() },
    size: (id: Target) => Array.from(docs[id]).length,
    get error() { return error },
    get analyzing() { return analyzing > 0 },
    get busy() { return saving || !loaded },
  }
}

export type Memory = ReturnType<typeof createMemory>
