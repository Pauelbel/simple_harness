import { Channel, invoke, isTauri } from '@tauri-apps/api/core'
import { modelDevRequest } from '../../../plugins/models/dev-model-client'
import type { PluginUI } from '../../../plugins/plugin-ui'

import type { Connection, Profile } from './model-server'
export type { Profile } from './model-server'
export type Message = { role: 'user' | 'assistant' | 'system'; content: string }
export type Answer = { content: string; reasoning?: string }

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

export async function probe({model, ...connection}: Profile, apiKey?: string) {
  const options = credentials(connection, apiKey)
  const result = isTauri() ? await invoke<string>('chat_request', { action: 'probe', ...options, model })
    : await modelDevRequest<string>('probe', connection.server, model)
  if (!result?.trim()) throw Error('Модель вернула пустой ответ.')
  return result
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

type ReplyOptions = { images?: string[]; temperature?: number; onUpdate?: (answer: Answer) => void; runId?: string; signal?: AbortSignal; maxTokens?: number; botId?:string; maxInput?:number; reviewGoal?:boolean }

export async function reply(profile: Profile, messages: Message[], options: ReplyOptions = {}) {
  const { images = [], temperature, onUpdate, runId, signal, maxTokens, botId, maxInput } = options
  const stop = () => { if (runId) void invoke('chat_cancel', { runId }).catch(() => undefined) }
  signal?.throwIfAborted()
  let result: Answer
  if (isTauri()) {
    signal?.addEventListener('abort', stop, {once:true})
    try {
      result = await invoke<Answer>(onUpdate ? 'chat_stream' : 'chat_request', {
        ...profile, messages, images, ...(onUpdate ? { progress: preview(onUpdate), temperature, runId, maxTokens, botId, maxInput, reviewGoal: options.reviewGoal } : { action: 'reply' }),
      })
    } finally { signal?.removeEventListener('abort', stop) }
  } else {
    result = await modelDevRequest<Answer>('reply', profile.server, profile.model, messages, signal, true, temperature, maxTokens)
  }
  signal?.throwIfAborted()
  if (!result?.content?.trim() || result.content.length > 24000) throw Error('Ответ пуст или слишком длинный.')
  return result
}

export const imageRequest: PluginUI['request'] = (action, data) => {
  if (action === 'image-store') return invoke('chat_image_store', data as Record<string, unknown>)
  if (action === 'image-preview') return invoke('chat_image_preview', data as Record<string, unknown>)
  throw Error('Неизвестное действие с вложением.')
}
