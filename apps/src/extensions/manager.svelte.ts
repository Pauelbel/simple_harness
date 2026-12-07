import { isTauri } from '@tauri-apps/api/core'
import { buildSettingsTabs, pluginUpdates, type CatalogPlugin, type InstalledModule } from './module-settings'
import * as packages from './release-plugins'

export interface ExtensionSource {
  current(): Promise<InstalledModule[]>
  offers(): Promise<CatalogPlugin[]>
  install(id: string, version: string): Promise<InstalledModule>
  enable(id: string, enabled: boolean): Promise<InstalledModule>
  remove(id: string): Promise<void>
}

export const packageLab = import.meta.env.MODE === 'package-lab' || __MSA_MODELS_CANDIDATE__
const builtins = new Set(['package:chat', 'package:models', 'package:memory'])
export const desktopPackages = isTauri() && !__MSA_MODELS_CANDIDATE__

function packageId(id: string) {
  if (!desktopPackages) return id
  const name = packages.releaseId(id)
  if (!name) throw Error('Некорректный идентификатор расширения.')
  return name
}

export function createExtensions() {
  let source: ExtensionSource | undefined
  let modules = $state<InstalledModule[]>([])
  let catalog = $state<CatalogPlugin[]>([])
  let status = $state('')
  let checking = $state(false)
  let loaded = false
  const enabled = $derived(modules.filter(entry => entry.installed)
    .sort((a, b) => a.manifest.label.localeCompare(b.manifest.label, 'ru') || a.manifest.id.localeCompare(b.manifest.id)))
  const shortcuts = $derived(enabled.filter(item => item.sidebar?.target !== 'settings'))
  const tabs = $derived(buildSettingsTabs(modules, packageLab))
  const updates = $derived(pluginUpdates(modules, catalog))

  async function refresh() {
    if (checking) return
    checking = true
    try {
      if (desktopPackages) source = packages
      else if (packageLab) {
        source = (await import('../../../plugins/preview')).source
      }
      if (!source) return
      if (!loaded) {
        const installed = await source.current()
        modules = installed.filter(item => packageLab || !builtins.has(item.manifest.id))
        loaded = true
      }
      if (packageLab) catalog = await source.offers()
      status = ''
    } catch (reason) {
      catalog = []
      status = reason instanceof Error ? reason.message : String(reason)
    } finally {
      checking = false
    }
  }

  function backend() {
    if (!source || !loaded) throw Error('Сначала обновите каталог плагинов.')
    return source
  }

  function remember(item: InstalledModule) {
    modules = [...modules.filter(entry => entry.manifest.id !== item.manifest.id), item]
  }

  return {
    get modules() { return modules },
    get catalog() { return catalog },
    get enabled() { return enabled },
    get shortcuts() { return shortcuts },
    get tabs() { return tabs },
    get updates() { return updates },
    get checking() { return checking },
    get status() { return status },
    refresh,
    async install(offer: CatalogPlugin) {
      remember(await backend().install(packageId(offer.manifest.id), offer.version))
    },
    installFile: desktopPackages ? async (source: string) => {
      backend()
      if (!packageLab && builtins.has('package:' + JSON.parse(source)?.id)) throw Error('Этот раздел уже встроен в приложение.')
      remember(await packages.installFile(source))
    } : undefined,
    async enable(id: string, value: boolean) {
      remember(await backend().enable(packageId(id), value))
    },
    async remove(id: string) {
      await backend().remove(packageId(id))
      modules = modules.filter(entry => entry.manifest.id !== id)
    },
  }
}
