import { invoke, isTauri } from '@tauri-apps/api/core'
import { fingerprintText } from '../../../plugins/memory/memory'
import { reply, type Message, type Profile } from './model'
import {
  factKey, indexMemory, instruction, isExplicit, memoryPlan, parseFacts, recentContext, selectMemory, shouldAnalyze, unsafe,
  MemoryConflict, related, reviewInstruction,
  type Fact,
} from './memory-facts'

export const sections = [
  { id: 'user', name: 'Обо мне', limit: 8000, hint: 'Предпочтения, привычки и стиль общения' },
  { id: 'memory', name: 'Договорённости', limit: 16000, hint: 'Рабочая среда и постоянные договорённости' },
] as const
export type Target = typeof sections[number]['id']
export type MemoryAnalysis = { prompt: string; version: number; context: Message[]; beforeReply: boolean }
export type MemoryRoot = { path: string; custom: boolean }
export async function getMemoryRoot(): Promise<MemoryRoot> {
  return isTauri() ? invoke('get_memory_root') : {path: 'Документы/Simple Harness/notes/.memory', custom:false}
}

export function createMemory() {
  const key = (id: Target) => 'simple-harness.memory.' + id
  let root = ''
  let docs = $state({user:'', memory:''})
  let error = $state('')
  let loaded = $state(false)
  let saving = $state(false)
  let analyzing = $state(0)
  let revision = 0
  let pending = Promise.resolve()
  const analyses = new Set<Promise<boolean>>()
  const entries = (id: Target) => docs[id].split(/\r?\n(?:§|[ \t]*)\r?\n/u).map(s => s.trim()).filter(Boolean)

  // Serialize disk access, not network requests. A late analysis cannot replace a manual edit.
  function enqueue<T>(operation: () => Promise<T>) {
    const task = pending.then(operation)
    pending = task.then(() => {}, () => {})
    return task
  }

  async function load() {
    try {
      const {path} = await getMemoryRoot()
      const read = async (target: Target) => isTauri()
        ? invoke<string>('read_memory', {target, root:path})
        : localStorage.getItem(key(target)) ?? ''
      const [user, memory] = await Promise.all([read('user'), read('memory')])
      if (root !== path || docs.user !== user || docs.memory !== memory) {
        revision++
        root = path
        docs = {user, memory}
      }
      loaded = true
      error = ''
    } catch (reason) {
      revision++
      loaded = false
      docs = {user:'', memory:''}
      error = 'Не удалось прочитать память. ' + String(reason)
    }
  }
  const reload = () => enqueue(load)
  void reload()

  function entrySlot(target: Target, previous: string) {
    const items = entries(target)
    const index = previous ? items.indexOf(previous) : items.length
    // Reserve the entry's place so separators count exactly as they will on disk.
    if (index >= 0) items[index] = ''
    const limit = sections.find(s => s.id === target)!.limit
    const capacity = limit - Array.from(items.join('\n\n')).length
    return { items, index, capacity }
  }

  async function write(target: Target, previous: string, value: string) {
    if (!loaded || saving) throw Error('Дождитесь окончания записи.')
    const text = value.trim()
    if (text === previous) return false
    if (text && unsafe(text)) {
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
    try {
      if (isTauri()) await invoke('write_memory', {target, root, previous:docs[target], content})
      else {
        if ((localStorage.getItem(key(target)) ?? '') !== docs[target]) throw Error('Память изменилась. Обновите раздел.')
        localStorage.setItem(key(target), content)
      }
      docs[target] = content
      revision++
      error = ''
      return true
    } finally { saving = false }
  }

  const records = $derived({ user:entries('user'), memory:entries('memory') })
  const index = $derived(indexMemory(records))
  function context(prompt: string, limit: number) {
    return selectMemory(index, prompt, limit).context
  }

  function reportFailure(reason: unknown) {
    error = 'Память не обновилась. ' + (reason instanceof Error ? reason.message : String(reason))
  }

  async function apply(facts: Fact[]) {
    let updated = false
    for (const {target, previous, text} of facts) {
      if (await write(target, previous, text)) updated = true
    }
    return updated
  }

  async function prepare(prompt: string, history: readonly Message[], signal: AbortSignal) {
    // Let a correction finish before a follow-up (including one in another chat)
    // reads the shared memory. Manual edits never wait for the model.
    if (analyses.size && !signal.aborted) {
      let stopWaiting: () => void
      const stopped = new Promise<void>(resolve => { stopWaiting = resolve })
      signal.addEventListener('abort',stopWaiting!,{once:true})
      try { await Promise.race([Promise.all(analyses),stopped]) }
      finally { signal.removeEventListener('abort',stopWaiting!) }
    }
    signal.throwIfAborted()
    return enqueue(async () => {
      await load()
      signal.throwIfAborted()
      let notice = ''
      if (!loaded) return {notice}
      const {facts, remaining} = memoryPlan(prompt, records, recentContext(history.slice(-2)).at(-1)?.content)
      if (facts.length) {
        try {
          notice = await apply(facts) ? 'Память обновлена' : 'Уже в памяти'
        } catch (reason) {
          reportFailure(reason)
          return {notice}
        }
      } else if (isExplicit(prompt) && !shouldAnalyze(prompt, [])) {
        error = 'Не удалось выделить безопасную запись. Уточните просьбу или откройте «Память».'
        return {notice}
      }
      const context = recentContext(history)
      const analysis = shouldAnalyze(remaining,context)
        ? {prompt:remaining, version:revision, context, beforeReply:isExplicit(remaining) || related(remaining,records)}
        : undefined
      return {notice, analysis}
    })
  }

  async function extract(profile: Profile, {prompt, version, context}: MemoryAnalysis, signal?: AbortSignal) {
    if (!loaded || version !== revision) return false
    const {selected} = selectMemory(index, prompt, 6000)
    const data = {message:prompt, context, ...selected}
    const request = async (review:boolean) => {
      const {content} = await reply(profile, [
        {role:'system', content:review ? instruction + ' ' + reviewInstruction : instruction},
        {role:'user', content:JSON.stringify(data)},
      ], signal ? {signal, runId:crypto.randomUUID(), onUpdate:()=>{}} : {})
      signal?.throwIfAborted()
      if (revision !== version) return []
      return parseFacts(content, prompt, selected, review, context)
    }
    analyzing++
    try {
      let proposal: Fact[]
      try {
        proposal = await request(false)
      } catch (reason) {
        if (!(reason instanceof MemoryConflict)) throw reason
        proposal = await request(true)
        if (!proposal.length) throw reason
      }
      return await enqueue(async () => {
        signal?.throwIfAborted()
        if (revision !== version) return false
        const facts = proposal.filter(({target, previous, text}) => {
          if (previous && !selected[target].includes(previous)) return false
          // Identity and forms of address are managed by explicit user requests.
          const protectedKey = (value:string) => ['name','address'].includes(factKey(value) ?? '')
          return !protectedKey(previous) && !protectedKey(text)
        })
        if (!facts.length && isExplicit(prompt)) {
          throw Error('Уточните, какую запись изменить, или откройте «Память».')
        }
        try {
          return await apply(facts)
        } catch (reason) {
          reportFailure(reason)
          return false
        }
      })
    } catch (reason) {
      if (!signal?.aborted && version === revision) reportFailure(reason)
      return false
    } finally { analyzing-- }
  }

  function observe(profile: Profile, analysis: MemoryAnalysis, signal?: AbortSignal) {
    const task = extract(profile, analysis, signal)
    analyses.add(task)
    return task.finally(() => analyses.delete(task))
  }

  return {
    entries, observe, prepare, reload, context,
    flush: () => pending,
    change: (target: Target, previous: string, text: string) => enqueue(() => write(target, previous, text)),
    size: (id: Target) => Array.from(docs[id]).length,
    capacity: (target: Target, previous: string) => entrySlot(target, previous).capacity,
    get error() { return error },
    get analyzing() { return analyzing > 0 },
    get busy() { return saving || !loaded },
    get saving() { return saving },
  }
}

export type Memory = ReturnType<typeof createMemory>
