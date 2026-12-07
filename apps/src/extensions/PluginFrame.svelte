<script lang="ts">
  import { convertFileSrc, invoke } from '@tauri-apps/api/core'
  import { onMount } from 'svelte'
  import { profile, readData, releaseId, saveData, type PluginId } from './release-plugins'

  import type { InstalledModule } from './module-settings'
  import PluginFrame from './PluginFrame.svelte'

  type Service = 'context' | 'observe'
  let { id, title, dark, plugins, view }: {
    id: PluginId; title: string; dark: boolean; plugins: InstalledModule[]; view: 'workspace' | 'settings' | 'service'
  } = $props()
  let hidden = $derived(view === 'service')
  let descriptor = $derived(plugins.find(item => item.installed && releaseId(item.manifest.id) === id)?.sidebar)
  function provider(name: string) {
    if (!descriptor?.uses.includes(name)) return undefined
    return plugins.find(item => item.installed && item.sidebar?.provides.includes(name))
  }
  let modelProvider = $derived(releaseId(provider('completion')?.manifest.id))
  let contextProvider = $derived(!hidden && view === 'workspace' ? provider('context') : undefined)
  let contextId = $derived(releaseId(contextProvider?.manifest.id))
  let contextFrame: PluginFrame | undefined = $state()
  let frame: HTMLIFrameElement = $state()!
  let src = $state('')
  let problem = $state('')
  let port = $state.raw<MessagePort>()
  let sequence = 0
  const requests = new Map<number, (ok: boolean, value: unknown) => void>()
  export async function memoryService(service: Service, prompt: string) {
    if (!port || !descriptor?.provides.includes('context')) throw Error('Память ещё загружается. Повторите отправку.')
    const seq = ++sequence
    return new Promise((resolve, reject) => {
      const timer = window.setTimeout(() => {
        requests.delete(seq)
        reject(Error('Память не ответила. Откройте вкладку плагина и повторите.'))
      }, 45000)
      requests.set(seq, (ok, value) => {
        clearTimeout(timer)
        requests.delete(seq)
        if (ok) resolve(value)
        else reject(Error(String(value)))
      })
      port!.postMessage({ service, seq, prompt })
    })
  }

  async function perform(action: string, data: unknown) {
    if (action === 'save') return saveData(id, data)
    if (!data || typeof data !== 'object' || Array.isArray(data)) throw Error('Проверьте параметры действия плагина.')
    const args = data as Record<string, unknown>
    if (descriptor?.provides.includes('completion') && (action === 'model-list' || action === 'model-probe')) {
      return invoke('release_model_request', { provider: id, action: action === 'model-list' ? 'list' : 'probe', server: args.server, model: args.model })
    }
    if (modelProvider && action === 'model-reply') {
      return invoke('release_model_request', { provider: modelProvider, consumer: id, action: 'reply', ...profile(modelProvider), messages: args.messages, images: args.images })
    }
    if (contextFrame && contextId && (action === 'memory-context' || action === 'memory-observe')) {
      if (typeof args.prompt !== 'string' || args.prompt.length > 65536) throw Error('Сообщение для памяти слишком велико.')
      return contextFrame.memoryService(action === 'memory-context' ? 'context' : 'observe', args.prompt)
    }
    if (descriptor?.uses.includes('images') && action === 'image-store') {
      return invoke('release_image_store', { owner: id, bytes: args.bytes, preview: args.preview })
    }
    if (descriptor?.uses.includes('images') && action === 'image-preview') {
      return invoke('release_image_preview', { owner: id, id: args.id })
    }
    throw Error('Действие недоступно. Проверьте подключённые плагины в настройках.')
  }

  onMount(() => {
    const timer = window.setTimeout(() => { problem = 'Не удалось открыть плагин. Откройте каталог и проверьте установку.' }, 10000)
    function connect(event: MessageEvent) {
      if (event.origin !== 'null' || event.source !== frame?.contentWindow || event.data?.type !== 'msa-ready' || port) return
      clearTimeout(timer)
      try {
        const init = { type: 'msa-init', id, dark, view, modelEnabled: !!modelProvider, memoryEnabled: !!contextId,
          stored: readData(id), modelProfile: modelProvider ? profile(modelProvider) : { server: '', model: '' } }
        const channel = new MessageChannel()
        port = channel.port1
        port.onmessage = async ({ data: request }) => {
          if (!request || typeof request !== 'object') return
          if (Number.isSafeInteger(request.serviceResult)) {
            requests.get(request.serviceResult)?.(request.ok === true, request.ok ? request.value : request.error)
            return
          }
          if (!Number.isSafeInteger(request.seq)) return
          try {
            const value = await perform(request.action, request.data)
            port?.postMessage({ seq: request.seq, ok: true, value })
          } catch (reason) {
            port?.postMessage({ seq: request.seq, ok: false, error: reason instanceof Error ? reason.message : String(reason) })
          }
        }
        frame.contentWindow!.postMessage(init, '*', [channel.port2])
        problem = ''
      } catch {
        problem = 'Не удалось прочитать данные плагина. Проверьте доступ к хранилищу приложения.'
      }
    }
    window.addEventListener('message', connect)
    // convertFileSrc encodes slashes in paths, build from its platform-specific protocol origin.
    src = new URL('/' + id + '/index.html', convertFileSrc('index.html', 'msa-plugin')).href
    return () => {
      window.removeEventListener('message', connect)
      clearTimeout(timer)
      port?.close()
      port = undefined
      for (const finish of requests.values()) finish(false, 'Вкладка плагина закрыта.')
    }
  })
  $effect(() => { port?.postMessage({ type: 'msa-theme', dark }) })
</script>

{#if contextId && contextProvider}
  <PluginFrame id={contextId} title={contextProvider.manifest.label + ' · сервис'} view="service" {dark} {plugins} bind:this={contextFrame} />
{/if}
{#if problem && !hidden}<p class="error-banner" role="alert">{problem}</p>{/if}
{#if src}<iframe bind:this={frame} {src} {title} {hidden} sandbox="allow-scripts allow-forms" referrerpolicy="no-referrer"></iframe>{/if}

<style>
  iframe { flex: 1; width: 100%; min-height: 0; border: 0; }
  iframe[hidden] { display: none; }
</style>
