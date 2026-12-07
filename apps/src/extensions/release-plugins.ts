import { invoke } from '@tauri-apps/api/core'
import type { CatalogPlugin, InstalledModule, PluginInterface } from './module-settings'

export type PluginId = string
export function isPluginId(value: unknown): value is PluginId {
  return typeof value === 'string' && /^[a-z][a-z0-9-]{0,39}$/.test(value)
    && !/^(con|aux|nul|prn|com\d|lpt\d)$/.test(value)
}
export function releaseId(tab: string | undefined) {
  const id = tab?.startsWith('package:') && tab.slice(8)
  return isPluginId(id) ? id : undefined
}

type Listing = { id: PluginId; version: string; label: string; description: string }
type Receipt = Listing & { enabled: boolean; sidebar: PluginInterface }
function asOffer(entry: Listing): CatalogPlugin {
  return { version: entry.version, manifest: {
    schemaVersion: 1, id: 'package:' + entry.id, label: entry.label, description: entry.description,
    setting: { label: entry.label, default: true },
  } }
}
function installed(entry: Receipt): InstalledModule {
  return { ...asOffer(entry), sidebar: entry.sidebar, installed: entry.enabled, value: true }
}
export async function offers() { return (await invoke<Listing[]>('release_offers')).map(asOffer) }
export async function current() { return (await invoke<Receipt[]>('release_current')).map(installed) }
export async function install(id: PluginId, version: string) {
  return installed(await invoke<Receipt>('release_install', { id, version }))
}
export async function installFile(source: string) {
  return installed(await invoke<Receipt>('release_install_file', { source }))
}
export async function enable(id: PluginId, enabled: boolean) {
  return installed(await invoke<Receipt>('release_enable', { id, enabled }))
}
function dataKey(id: PluginId) { return 'my-simple-ai.plugins.release.' + id + '.v1' }
export function readData(id: PluginId) { return localStorage.getItem(dataKey(id)) }
export function saveData(id: PluginId, data: unknown) {
  if (typeof data !== 'string' || data.length > 2 * 1024 * 1024) throw Error('Данные плагина превышают допустимый размер.')
  localStorage.setItem(dataKey(id), data)
}
export async function remove(id: PluginId) {
  await invoke('release_remove', { id })
  localStorage.removeItem(dataKey(id))
}
export function profile(provider: PluginId) {
  const raw = readData(provider)
  if (raw) {
    try {
      const saved = JSON.parse(raw)
      if (typeof saved?.server === 'string' && typeof saved?.model === 'string') return { server: saved.server, model: saved.model }
    } catch { /* History and memory remain accessible while the model profile is reconfigured. */ }
  }
  return { server: '', model: '' }
}
