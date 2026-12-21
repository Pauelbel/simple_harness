// Keep the signed packages reproducible when the desktop theme changes.
import './package-base.css'
import './plugin-ui.css'

export type Init = {
  id: string
  view?: 'workspace' | 'settings' | 'service'
  dark: boolean
  stored: string | null
  modelEnabled: boolean
  memoryEnabled: boolean
  modelProfile: { server: string; model: string }
}
type Service = (action: 'context' | 'observe', prompt: string) => Promise<unknown>
export type PluginUI = {
  init: Init
  target: HTMLElement
  request: <T>(action: string, data: unknown) => Promise<T>
  save: (value: string) => Promise<void>
  serve: (handler: Service) => void
}

export function start(id: string, mount: (ui: PluginUI) => void) {
  function initialize(event: MessageEvent) {
    if (event.source !== parent || event.data?.type !== 'msa-init' ||
        event.data.id !== id || event.ports.length !== 1) return
    window.removeEventListener('message', initialize)
    const init: Init = event.data
    const port = event.ports[0]
    let sequence = 0
    const pending = new Map<number, (ok: boolean, value: unknown) => void>()
    let service: Service | undefined
    const root = document.documentElement
    root.lang = 'ru'
    root.classList.add('app-frame', 'plugin-frame')
    root.classList.toggle('light', !init.dark)
    const target = document.createElement('main')
    target.className = init.view === 'workspace' ? 'plugin-workspace' : 'settings-content'
    const notice = document.createElement('p')
    notice.setAttribute('role', 'alert')
    notice.hidden = true
    const placeholder = document.getElementById('app')
    if (placeholder) placeholder.replaceWith(notice, target)
    else document.body.append(notice, target)

    function request<T>(action: string, data: unknown) {
      const seq = ++sequence
      return new Promise<T>((resolve, reject) => {
        const timer = setTimeout(() => {
          pending.delete(seq)
          reject(Error('Приложение не ответило. Открой вкладку плагина снова.'))
        }, action === 'model-reply' ? 125_000 : 90_000)
        pending.set(seq, (ok, value) => {
          clearTimeout(timer)
          if (ok) resolve(value as T)
          else reject(Error(typeof value === 'string' ? value : 'Не удалось выполнить действие. Повтори попытку.'))
        })
        port.postMessage({ seq, action, data })
      })
    }

    let latestSave = 0
    async function save(value: string) {
      const revision = ++latestSave
      try {
        await request('save', value)
        if (revision === latestSave) notice.hidden = true
      } catch (reason) {
        if (revision === latestSave) {
          notice.textContent = 'Изменения не сохранены. ' + (reason instanceof Error ? reason.message : '')
          notice.hidden = false
        }
        throw reason
      }
    }
    port.onmessage = async ({ data }) => {
      if (data?.type === 'msa-theme' && typeof data.dark === 'boolean') {
        root.classList.toggle('light', !data.dark)
      } else if (data?.service === 'context' || data?.service === 'observe') {
        try {
          if (!service || typeof data.prompt !== 'string') throw Error('Сервис памяти недоступен.')
          const value = await service(data.service, data.prompt)
          port.postMessage({ serviceResult: data.seq, ok: true, value })
        } catch (reason) {
          port.postMessage({ serviceResult: data.seq, ok: false, error: reason instanceof Error ? reason.message : 'Не удалось обратиться к памяти.' })
        }
      } else {
        const finish = pending.get(data?.seq)
        if (!finish) return
        pending.delete(data.seq)
        finish(data.ok === true, data.ok ? data.value : data.error)
      }
    }
    try { mount({ init, target, request, save, serve: handler => { service = handler } }) }
    catch {
      notice.textContent = 'Не удалось открыть плагин. Проверь сохранённые настройки и версию пакета.'
      notice.hidden = false
    }
  }
  window.addEventListener('message', initialize)
  parent.postMessage({ type: 'msa-ready' }, '*')
}
