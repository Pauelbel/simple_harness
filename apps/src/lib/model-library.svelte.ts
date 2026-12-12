import { SvelteMap } from 'svelte/reactivity'
import { modelPresets } from '../../../plugins/models/provider.mjs'
import { baseUrl, type Profile } from './model-server'

const key = 'simple-harness.model.v1'
const empty: Profile = { server: modelPresets.ollama, model: '' }
const lifetime = 5 * 60_000
export const statusLabels = {
  unknown: 'Не проверена', pending: 'Проверяю…', online: 'Отвечает', offline: 'Нет ответа',
}
type Status = keyof typeof statusLabels

export function modelId(profile: Profile) {
  return JSON.stringify([profile.server, !!profile.compatible, profile.model])
}

function parse(value: Partial<Profile> | null): Profile | undefined {
  if (typeof value?.server !== 'string' || typeof value.model !== 'string' || !value.model.trim()) return
  try {
    return { server: baseUrl(value.server, !!value.compatible), model: value.model.trim(),
      ...(value.compatible ? {compatible: {useSaved: value.compatible.useSaved === true}} : {}) }
  } catch { return }
}

function read() {
  try {
    const data = JSON.parse(localStorage.getItem(key) ?? 'null')
    const selected = parse(data) ?? empty
    // Older versions stored just the active profile.
    const saved = new Map<string, Profile>()
    for (const item of Array.isArray(data?.saved) ? data.saved : []) {
      const profile = parse(item)
      if (profile) saved.set(modelId(profile), profile)
    }
    if (selected.model) saved.set(modelId(selected), selected)
    return { selected, saved: [...saved.values()] }
  } catch { return { selected: empty, saved: [] } }
}

export function createModelLibrary() {
  let profiles = $state(read())
  const embeddingKey='simple-harness.memory-embedding-model.v1'
  let embeddingId=$state(localStorage.getItem(embeddingKey) ?? '')
  const embeddingChoices=$derived(profiles.saved.filter(profile=>!profile.compatible))
  const embedding=$derived(embeddingChoices.find(profile=>modelId(profile)===embeddingId))
  const checks = new SvelteMap<string, {status: Status}>()

  function persist(selected: Profile, saved: Profile[]) {
    try { localStorage.setItem(key, JSON.stringify({ ...selected, saved })) }
    catch { throw Error('Не удалось сохранить модели. Проверьте свободное место.') }
    profiles = { selected, saved }
  }

  function save(profile: Profile, keyChanged = false, testedAt = 0) {
    const id = modelId(profile)
    const saved = profiles.saved.map(item => {
      if (keyChanged && profile.compatible && item.compatible && item.server === profile.server) {
        checks.delete(modelId(item))
        return { ...item, compatible: profile.compatible }
      }
      return modelId(item) === id ? profile : item
    })
    if (!saved.some(item => modelId(item) === id)) saved.push(profile)
    persist(profile, saved)
    if (keyChanged && testedAt) record(id, 'online', testedAt)
  }

  function remove(profile: Profile) {
    const id = modelId(profile)
    persist(modelId(profiles.selected) === id ? empty : profiles.selected,
      profiles.saved.filter(item => modelId(item) !== id))
    checks.delete(id)
  }

  function status(profile: Profile) {
    return checks.get(modelId(profile))?.status ?? 'unknown'
  }

  function record(id: string, status: Status, when = Date.now()) {
    const remaining = lifetime - (Date.now() - when)
    if (remaining <= 0) return
    const result = {status}
    checks.set(id, result)
    setTimeout(() => { if (checks.get(id) === result) checks.delete(id) }, remaining)
  }

  // Only a completed chat reply or explicit test proves the model can respond.
  async function track<T>(profile: Profile, request: () => Promise<T>, signal?: AbortSignal): Promise<T> {
    const id = modelId(profile)
    const attempt = {status: 'pending' as Status}
    checks.set(id, attempt)
    try {
      const result = await request()
      if (checks.get(id) === attempt) record(id, 'online')
      return result
    } catch (error) {
      if (checks.get(id) === attempt) {
        if (signal?.aborted) checks.delete(id)
        else record(id, 'offline')
      }
      throw error
    }
  }

  return {
    get embedding() { return embedding },
    get embeddingChoices() { return embeddingChoices },
    selectEmbedding(id:string) {
      if(id && !embeddingChoices.some(profile=>modelId(profile)===id)) throw Error('Выберите сохранённую локальную модель.')
      localStorage.setItem(embeddingKey,id)
      embeddingId=id
    },
    get selected() { return profiles.selected },
    get saved() { return profiles.saved },
    save, remove, status, track,
  }
}
export type ModelLibrary = ReturnType<typeof createModelLibrary>
