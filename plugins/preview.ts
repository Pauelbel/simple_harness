// Browser playground and the old model-provider test build only. Desktop uses signed packages.
import type { ExtensionSource } from '../apps/src/extensions/manager.svelte'
import { moduleRegistryKey, readModuleRegistry, applyCatalogPlugin, type CatalogPlugin, type InstalledModule } from '../apps/src/extensions/module-settings'
import * as dev from './models/dev-models-package'
import * as candidate from './models/native-models'

const preview = (id: string, label: string, description: string): CatalogPlugin => ({
  version: '0.1.0', manifest: { schemaVersion: 1, id, label, description, setting: { label: 'Предпросмотр', default: true } },
})
const entries = [
  preview('chat-preview', 'Чат (dev)', 'Локальные диалоги и черновики. Для ответа нужен плагин «Модели».'),
  preview('memory-preview', 'Память (dev)', 'Своя вкладка для просмотра, правки и удаления сохранённых фактов.'),
]
let available: Awaited<ReturnType<typeof dev.listModelsPackages>> = []
function registry() {
  return readModuleRegistry(localStorage.getItem(moduleRegistryKey))
}
function save(item: InstalledModule) {
  if (item.manifest.id === dev.modelsPackageId) dev.writeModelsPackage(localStorage, item)
  else {
    const remaining = registry().filter(entry => entry.manifest.id !== item.manifest.id)
    localStorage.setItem(moduleRegistryKey, JSON.stringify([...remaining, item]))
  }
  return item
}

const browser: ExtensionSource = {
  async current() {
    const saved = registry()
    const modules = entries.flatMap(plugin => {
      const entry = saved.find(item => item.manifest.id === plugin.manifest.id)
      return entry ? [{ ...entry, ...plugin }] : []
    })
    const models = dev.readModelsPackage(localStorage)
    return models ? [...modules, models] : modules
  },
  async offers() {
    try {
      available = await dev.listModelsPackages()
      return [...entries, ...available.map(dev.asCatalogPlugin)]
    } catch (reason) {
      available = []
      const detail = reason instanceof Error && !(reason instanceof TypeError) ? reason.message + ' ' : ''
      throw Error(detail + (dev.githubPluginSource ? 'Каталог пакетов GitHub недоступен. Уже установленные пакеты доступны.'
        : 'Не удалось загрузить локальный список пакетов. Уже установленные пакеты доступны.'))
    }
  },
  async install(id, version) {
    const builtin = entries.find(entry => entry.manifest.id === id && entry.version === version)
    if (builtin) return save(applyCatalogPlugin([], builtin)[0])
    const entry = available.find(item => item.id === id && item.version === version)
    if (!entry) throw Error('Версия пакета изменилась. Обновите список плагинов.')
    return save(await dev.activateModelsPackage(dev.readModelsPackage(localStorage), entry))
  },
  async enable(id, enabled) {
    const item = (await browser.current()).find(item => item.manifest.id === id)
    if (!item) throw Error('Обновите список плагинов.')
    return save({ ...item, installed: enabled })
  },
  async remove(id) {
    if (id === dev.modelsPackageId) {
      localStorage.removeItem(dev.modelProfileKey)
      dev.writeModelsPackage(localStorage, undefined)
      return
    }
    localStorage.setItem(moduleRegistryKey, JSON.stringify(registry().filter(entry => entry.manifest.id !== id)))
    if (id === 'chat-preview') localStorage.removeItem('my-simple-ai.plugins.chat.v1')
    if (id === 'memory-preview') localStorage.removeItem('my-simple-ai.plugins.memory.v1')
  },
}

export const source: ExtensionSource = __MSA_MODELS_CANDIDATE__ ? {
  async current() { const item = await candidate.current(); return item ? [item] : [] },
  async offers() { const item = await candidate.offer(); return item ? [item] : [] },
  install: (_, version) => candidate.install(version),
  enable: (_, enabled) => candidate.enable(enabled),
  remove: candidate.remove,
} : browser
