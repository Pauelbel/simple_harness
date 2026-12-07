import type { CatalogPlugin, InstalledModule, ModulePackage } from '../../apps/src/extensions/module-settings'
import { applyCatalogPlugin, readModuleRegistry } from '../../apps/src/extensions/module-settings'
import { loadPackageCatalog, loadSignedPackageCatalog, loadPluginPackage, packageCatalogUrl, type PackageEntry } from './plugin-package'
import { githubPluginSource, githubCatalogKey } from './dev-plugin-source'
import { modelProfileKey } from './dev-model-client'

export { githubPluginSource, modelProfileKey }



export const modelsPackageId = 'models'
export const modelsPackageRegistryKey = githubPluginSource
  ? 'my-simple-ai.plugins.models.github-package.v1'
  : 'my-simple-ai.plugins.models.package.v1'
const root = '/__msa-dev/plugin-packages/'

const fetchDevPackage: typeof fetch = (input, options) => {
  if (input === packageCatalogUrl) return fetch(root + 'catalog.json', options)
  const match = typeof input === 'string' && /\/refs\/tags\/plugin-models-v(\d+\.\d+\.\d+)\/plugins\/models\/plugin\.json$/.exec(input)
  if (!match) throw new Error('В этой версии можно подключить только пакет «Модели».')
  return fetch(root + 'models/' + match[1] + '.json', options)
}

export async function listModelsPackages(): Promise<PackageEntry[]> {
  const entries = githubPluginSource ? await loadSignedPackageCatalog(githubCatalogKey) : await loadPackageCatalog(fetchDevPackage)
  return entries.filter(entry => entry.id === modelsPackageId)
}

function asModule(label: string, description: string): ModulePackage {
  return { schemaVersion: 1, id: modelsPackageId, label, description, setting: { label: 'Подключение модели', default: true } }
}

export function asCatalogPlugin(entry: PackageEntry): CatalogPlugin {
  return { version: entry.version, manifest: asModule('Модели', githubPluginSource
    ? 'Подключение Strata или Ollama. Пакет из подписанного каталога GitHub.'
    : 'Подключение локального сервера Strata или Ollama. Пакет для dev-версии.') }
}

export async function activateModelsPackage(current: InstalledModule | undefined, entry: PackageEntry) {
  let manifest
  try { manifest = await loadPluginPackage(entry, githubPluginSource ? fetch : fetchDevPackage) }
  catch (error) {
    if (error instanceof TypeError || (error instanceof DOMException && error.name === 'TimeoutError')) {
      throw new Error(githubPluginSource
        ? 'Не удалось скачать пакет «Модели» с GitHub. Проверьте доступ к GitHub и повторите.'
        : 'Не удалось скачать пакет «Модели». Проверьте, запущен ли dev-сервер, и попробуйте ещё раз.')
    }
    throw error
  }
  return applyCatalogPlugin(current ? [current] : [], {
    manifest: asModule(manifest.settingsTab.label, manifest.settingsTab.description), version: manifest.version,
  })[0]
}

export function readModelsPackage(storage: Storage): InstalledModule | undefined {
  const items = readModuleRegistry(storage.getItem(modelsPackageRegistryKey))
  if (items.length > 1 || items.some(item => item.manifest.id !== modelsPackageId || !item.version)) {
    throw new Error('Не удалось прочитать данные пакета «Модели».')
  }
  return items[0]
}

export function writeModelsPackage(storage: Storage, next: InstalledModule | undefined) {
  if (next) storage.setItem(modelsPackageRegistryKey, JSON.stringify([next]))
  else storage.removeItem(modelsPackageRegistryKey)
}
