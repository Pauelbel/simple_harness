import { Channel, invoke, isTauri } from '@tauri-apps/api/core'
import { modelDevRequest } from '../../../plugins/models/dev-model-client'
import { modelPresets } from '../../../plugins/models/provider.mjs'
import type { PluginUI } from '../../../plugins/plugin-ui'

import type { Connection, Profile } from './model-server'
export type { Profile } from './model-server'
export type Message = { role: 'user' | 'assistant' | 'system'; content: string }
export type Answer = { content: string; reasoning?: string }
const key = 'simple-harness.model.v1'

export function readProfile(): Profile {
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? 'null')
    if (typeof saved?.server === 'string' && typeof saved.model === 'string') {
      return { server:saved.server, model:saved.model,
        ...(saved.compatible ? {compatible:{useSaved:saved.compatible.useSaved === true}} : {}) }
    }
  } catch { /* The model can be configured again. */ }
  return { server: modelPresets.ollama, model: '' }
}

export function saveProfile(profile: Profile) {
  localStorage.setItem(key, JSON.stringify(profile))
}

function credentials({ server, compatible }: Connection, apiKey?: string) {
  if (!compatible) return {server}
  if (!isTauri() && (apiKey || compatible.useSaved || server.startsWith('https:'))) {
    throw Error('Серверы HTTPS и ключи API доступны в приложении для Windows.')
  }
  return { server, compatible: { useSaved: compatible.useSaved, apiKey:apiKey || undefined } }
}

export function discover(connection: Connection, apiKey?: string) {
  const options = credentials(connection, apiKey)
  return isTauri() ? invoke<string[]>('chat_request', { action: 'list', ...options })
    : modelDevRequest<string[]>('list', connection.server)
}

export function probe({model, ...connection}: Profile, apiKey?: string) {
  const options = credentials(connection, apiKey)
  return isTauri() ? invoke<string>('chat_request', { action: 'probe', ...options, model })
    : modelDevRequest<string>('probe', connection.server, model)
}

// Some servers put the reasoning in a leading tag split across several chunks.
function preview(onUpdate: (answer: Answer) => void) {
  const channel = new Channel<Answer>()
  let text = ''
  let reasoning = ''
  channel.onmessage = part => {
    text += part.content
    reasoning += part.reasoning ?? ''
    const body = text.trimStart()
    if (body && '<think>'.startsWith(body)) return
    if (!body.startsWith('<think>')) return onUpdate({ content: text, reasoning })
    const end = body.indexOf('</think>')
    const details = end < 0 ? body.slice(7).replace(/<\/?[a-z]*$/u, '') : body.slice(7, end)
    onUpdate({ content: end < 0 ? '' : body.slice(end + 8).trimStart(), reasoning: reasoning || details })
  }
  return channel
}

type ReplyOptions = { images?: string[]; temperature?: number; onUpdate?: (answer: Answer) => void }

export async function reply(profile: Profile, messages: Message[], options: ReplyOptions = {}) {
  const { images = [], temperature, onUpdate } = options
  const result = isTauri()
    ? await invoke<Answer>(onUpdate ? 'chat_stream' : 'chat_request', {
      ...profile, messages, images, ...(onUpdate ? { progress: preview(onUpdate), temperature } : { action: 'reply' }),
    })
    : await modelDevRequest<Answer>('reply', profile.server, profile.model, messages, undefined, true, temperature)
  if (!result?.content?.trim() || result.content.length > 24000) throw Error('Ответ пуст или слишком длинный.')
  return result
}

export const imageRequest: PluginUI['request'] = (action, data) => {
  if (action === 'image-store') return invoke('chat_image_store', data as Record<string, unknown>)
  if (action === 'image-preview') return invoke('chat_image_preview', data as Record<string, unknown>)
  throw Error('Неизвестное действие с вложением.')
}
