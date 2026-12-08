export type ModelProfile = { server: string; model: string }
export type ModelMessage = { role: string; content: string }
import { githubPluginSource } from './dev-plugin-source'

export const modelProfileKey = githubPluginSource
  ? 'my-simple-ai.models-github-preview.v1'
  : 'my-simple-ai.models-preview.v1'

export function readDevModel(): ModelProfile {
  try {
    const saved = JSON.parse(localStorage.getItem(modelProfileKey) ?? 'null')
    if (typeof saved?.server === 'string' && typeof saved?.model === 'string') {
      return { server: saved.server, model: saved.model }
    }
  } catch { /* No profile is configured. */ }
  return { server: '', model: '' }
}

export async function modelDevRequest<T>(
  action: 'list' | 'probe' | 'reply',
  server: string,
  model?: string,
  messages?: readonly ModelMessage[],
  signal?: AbortSignal,
  detailed = false,
  temperature?: number,
  maxTokens?: number,
): Promise<T> {
  const response = await fetch('/__msa-dev/models', {
    method: 'POST', signal,
    headers: { 'content-type': 'application/json', 'x-msa-dev': 'models' },
    body: JSON.stringify({ action, server, model, messages, detailed, temperature, maxTokens }),
  })
  const payload = await response.json()
  if (!response.ok) throw new Error(payload.error ?? 'Не удалось завершить запрос к модели.')
  return payload.data
}
