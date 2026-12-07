import { invoke } from '@tauri-apps/api/core'
import type { CatalogPlugin, InstalledModule, ModulePackage } from '../../apps/src/extensions/module-settings'

type NativeRecord = { version: string; enabled: boolean; tab: { label: string; description: string } }
export const modelProfileKey = 'my-simple-ai.plugins.models.native-profile.v1'

function settingManifest(label: string, description: string): ModulePackage {
  return { schemaVersion: 1, id: 'models', label, description, setting: { label: 'Локальная модель', default: true } }
}

function installed(value: NativeRecord): InstalledModule {
  return { version: value.version, installed: value.enabled, value: true,
    manifest: settingManifest(value.tab.label, value.tab.description) }
}

async function call<T>(command: string, args?: Record<string, unknown>) {
  try { return await invoke<T>('plugin_models_' + command, args) }
  catch (reason) { throw new Error(typeof reason === 'string' ? reason : 'Не удалось обратиться к плагину «Модели».') }
}

export async function offer(): Promise<CatalogPlugin | undefined> {
  const version = await call<string | null>('offer')
  if (!version) return
  return { version, manifest: settingManifest('Модели', 'Подключение Strata или Ollama из подписанного каталога GitHub.') }
}

export async function current() {
  const record = await call<NativeRecord | null>('current')
  return record ? installed(record) : undefined
}

export async function install(version: string) { return installed(await call<NativeRecord>('install', { version })) }
export async function enable(enabled: boolean) { return installed(await call<NativeRecord>('enable', { enabled })) }
export async function remove() {
  await call('remove')
  localStorage.removeItem(modelProfileKey)
}

export function listModels(server: string) { return call<string[]>('request', { server, action: 'list' }) }
export function testReply(server: string, model: string) { return call<string>('request', { server, model, action: 'probe' }) }
