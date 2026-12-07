import { invoke, isTauri } from '@tauri-apps/api/core'
import { localEndpoint } from '../../../plugins/models/provider.mjs'

export type Compatible = { useSaved: boolean }
export type Connection = { server: string; compatible?: Compatible }
export type Profile = Connection & { model: string }

export function baseUrl(source: string, compatible: boolean) {
  if (!compatible) return localEndpoint(source)
  const raw = source.trim()
  const invalid = 'Укажите адрес HTTPS или локальный адрес HTTP без пароля и параметров.'
  const authority = /^https?:\/\/([^/]+)/iu.exec(raw)?.[1]
  if (!authority || raw.length > 1024 || /[\\\s?#@%]/u.test(raw) || authority.endsWith(':') ||
      raw.split('/').some(part => part === '..' || part === '.')) throw Error(invalid)
  let url: URL
  try { url = new URL(raw) } catch { throw Error(invalid) }
  if (url.port === '0') throw Error(invalid)
  if (url.protocol === 'http:') {
    if (!/^(?:localhost|127\.0\.0\.1|\[::1\])(?::\d+)?$/iu.test(authority)) throw Error(invalid)
    if (url.hostname === 'localhost') url.hostname = '127.0.0.1'
  }
  return url.origin + (url.pathname.replace(/\/+$/u, '') || '/v1')
}

// Only the native credential store receives the key. The webview gets a boolean.
export async function modelKey(action: 'exists' | 'save' | 'remove', server: string, apiKey?: string) {
  if (!isTauri()) {
    if (action === 'exists') return false
    throw Error('Ключ API можно сохранить в приложении для Windows.')
  }
  try {
    return await invoke<boolean>('chat_key', { action, server, apiKey })
  } catch (reason) {
    if (String(reason).includes('chat_key')) throw Error('Для подключения с ключом перезапустите новую сборку приложения.')
    throw reason
  }
}
