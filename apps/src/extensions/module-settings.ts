export type ModulePackage = {
  schemaVersion: 1
  id: string
  label: string
  description: string
  setting: { label: string; default: boolean }
}

export type PluginInterface = {
  target: 'settings' | 'workspace'
  iconPath: string
  provides: string[]
  uses: string[]
}
export type InstalledModule = { sidebar?: PluginInterface; manifest: ModulePackage; installed: boolean; value: boolean; version?: string }

export const moduleRegistryKey = 'my-simple-ai.module-registry.v1'
const maxEntries = 24

function matchesShape(value: unknown, keys: string[]): value is Record<string, unknown> {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false
  return Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key))
}

function plainLabel(value: unknown, max: number): value is string {
  return typeof value === 'string' && value.trim().length > 0 && value.length <= max
    && !/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/u.test(value)
}

function validateModule(data: unknown): ModulePackage {
  if (!matchesShape(data, ['schemaVersion', 'id', 'label', 'description', 'setting'])) {
    throw new Error('В описании модуля не хватает полей или есть лишние.')
  }
  if (data.schemaVersion !== 1) throw new Error('Эта версия описания модуля не поддерживается.')
  if (typeof data.id !== 'string' || !/^[a-z][a-z0-9-]{0,39}$/.test(data.id) || coreTabIds.has(data.id)) {
    throw new Error('У модуля недопустимый идентификатор.')
  }
  if (!plainLabel(data.label, 48) || !plainLabel(data.description, 240) ||
    !matchesShape(data.setting, ['label', 'default']) || !plainLabel(data.setting.label, 72) ||
    typeof data.setting.default !== 'boolean') {
    throw new Error('Проверьте название, описание и настройку модуля.')
  }
  return {
    schemaVersion: 1, id: data.id, label: data.label, description: data.description,
    setting: { label: data.setting.label, default: data.setting.default },
  }
}

export function readModuleRegistry(source: string | null): InstalledModule[] {
  if (source === null) return []
  const parsed: unknown = JSON.parse(source)
  if (!Array.isArray(parsed) || parsed.length > maxEntries) throw new Error('Неверный список модулей.')
  const found = new Set<string>()
  return parsed.map(value => {
    const legacy = matchesShape(value, ['manifest', 'installed', 'value'])
    const current = matchesShape(value, ['manifest', 'installed', 'value', 'version']) && isVersion(value.version)
    if ((!legacy && !current) ||
      typeof value.installed !== 'boolean' || typeof value.value !== 'boolean') {
      throw new Error('Неверная запись модуля.')
    }
    const manifest = validateModule(value.manifest)
    if (found.has(manifest.id)) throw new Error('Дублирующийся модуль в списке.')
    found.add(manifest.id)
    return { manifest, installed: value.installed, value: value.value, ...(current ? { version: value.version as string } : {}) }
  })
}

export function buildSettingsTabs(registry: readonly InstalledModule[], packageLab = false) {
  return [
    ...commonTabs,
    packageLab ? { id: 'plugins', label: 'Плагины' } : { id: 'models', label: 'Модели' },
    ...registry.filter(entry => entry.installed && (packageLab || entry.manifest.id !== 'models')).map(({ manifest }) => ({ id: manifest.id, label: manifest.label })),
  ]
}

const commonTabs = [
  { id: 'general', label: 'Общие' },
  { id: 'notes', label: 'Заметки' },
]
// The diagnostic registry accepts the historical "models" package.
const coreTabIds = new Set([...commonTabs.map(tab => tab.id), 'plugins'])
export type CatalogPlugin = { version: string; manifest: ModulePackage }

function isVersion(value: unknown): value is string {
  return typeof value === 'string' && /^(0|[1-9]\d{0,3})(\.(0|[1-9]\d{0,3})){2}$/.test(value)
}

function newer(version: string, previous: string | undefined) {
  if (!previous) return true
  const a = version.split('.').map(Number)
  const b = previous.split('.').map(Number)
  const diff = a.map((n, i) => n - b[i]).find(n => n !== 0)
  return (diff ?? 0) > 0
}

export function pluginUpdates(registry: readonly InstalledModule[], catalog: readonly CatalogPlugin[]) {
  return catalog.filter(plugin => registry.some(entry => entry.installed && entry.manifest.id === plugin.manifest.id && newer(plugin.version, entry.version)))
}

export function applyCatalogPlugin(registry: readonly InstalledModule[], plugin: CatalogPlugin): InstalledModule[] {
  const prior = registry.find(entry => entry.manifest.id === plugin.manifest.id)
  if (prior?.version && prior.version !== plugin.version && !newer(plugin.version, prior.version)) throw new Error('Нельзя заменить плагин более старой версией.')
  if (prior?.installed && !newer(plugin.version, prior.version)) throw new Error('Эта версия уже подключена.')
  if (!prior && registry.length >= maxEntries) throw new Error('Достигнут предел списка плагинов.')
  const next = { ...plugin, installed: true, value: prior?.value ?? plugin.manifest.setting.default }
  return prior ? registry.map(entry => entry === prior ? next : entry) : [...registry, next]
}
