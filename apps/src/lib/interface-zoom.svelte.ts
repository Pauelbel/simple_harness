import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { onMount } from 'svelte'

const key = 'simple-harness.interface-zoom'
export const zoomLevels = [60, 70, 80, 90, 100, 110, 120, 130]

export function createZoom() {
  let percent = $state(100)
  let notice = $state('')
  let timer: ReturnType<typeof setTimeout>
  function show(text: string) {
    notice = text
    clearTimeout(timer)
    timer = setTimeout(() => { notice = '' }, 1400)
  }

  function set(value: number, announce = true) {
    if (!zoomLevels.includes(value)) return
    percent = value
    if (announce) show(value + ' %')
    const scale = value / 100
    // WebView2 zoom keeps the editor, dialogs and pointer coordinates in the same units.
    if (isTauri()) {
      void getCurrentWebview().setZoom(scale).catch(() => {
        // A running development host may predate the native zoom capability.
        if (percent === value) document.documentElement.style.zoom = String(scale)
      })
    } else document.documentElement.style.zoom = String(scale)
    try { localStorage.setItem(key, String(value)) } catch { /* Keep the session zoom. */ }
  }

  function shortcut(event: KeyboardEvent) {
    if (!event.ctrlKey || event.metaKey || event.altKey || event.isComposing) return
    const reset = event.key === '0' || ['Digit0','Numpad0'].includes(event.code)
    const plus = ['+', '='].includes(event.key) || ['Equal','NumpadAdd'].includes(event.code)
    const minus = event.key === '-' || ['Minus','NumpadSubtract'].includes(event.code)
    if (!reset && !plus && !minus) return
    event.preventDefault()
    event.stopPropagation()
    set(reset ? 100 : percent + (plus ? 10 : -10))
  }

  onMount(() => {
    try { set(Number(localStorage.getItem(key)), false) } catch { /* Leave the default scale. */ }
    window.addEventListener('keydown', shortcut, true)
    return () => {
      clearTimeout(timer)
      window.removeEventListener('keydown', shortcut, true)
    }
  })
  return { get percent() { return percent }, get notice() { return notice }, set }
}
export type InterfaceZoom = ReturnType<typeof createZoom>
