type FolderDrop = { target: string; position: 'before' | 'inside' | 'after' }

export function folderDrag(disabled: () => boolean, move: (source: string, drop: FolderDrop) => Promise<void>) {
  let draggedFolder = $state('')
  let dragPreview = $state({ x: 0, y: 0 })
  let folderDrop = $state<FolderDrop>()
  let folderPointer: { id: number; path: string; x: number; y: number; button: HTMLElement } | undefined
  let suppressFolderClick = false

  function startFolderDrag(event: PointerEvent, path: string) {
    if (event.button !== 0 || disabled()) return
    suppressFolderClick = false
    folderPointer = { id: event.pointerId, path, x: event.clientX, y: event.clientY, button: event.currentTarget as HTMLElement }
  }

  function clearFolderDrag() {
    draggedFolder = ''
    folderDrop = undefined
    folderPointer = undefined
  }

  function folderDropAt(x: number, y: number): FolderDrop | undefined {
    const element = document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-folder-drop]')
    const target = element?.dataset.folderDrop
    if (!element || target === undefined || target === draggedFolder || target.startsWith(draggedFolder + '/')) return
    const row = element.getBoundingClientRect()
    const relativeY = (y - row.top) / row.height
    const position = !target ? 'inside' : relativeY < 0.26 ? 'before' : relativeY > 0.74 ? 'after' : 'inside'
    return { target, position }
  }

  function moveFolderPointer(event: PointerEvent) {
    if (!folderPointer || event.pointerId !== folderPointer.id) return
    if (!draggedFolder) {
      if (Math.hypot(event.clientX - folderPointer.x, event.clientY - folderPointer.y) < 5) return
      draggedFolder = folderPointer.path
      suppressFolderClick = true
      folderPointer.button.setPointerCapture(event.pointerId)
    }
    dragPreview = {
      x: Math.max(0, Math.min(event.clientX + 12, window.innerWidth - 232)),
      y: Math.max(0, Math.min(event.clientY + 12, window.innerHeight - 38)),
    }
    folderDrop = folderDropAt(event.clientX, event.clientY)
  }

  async function finishFolderDrag(event: PointerEvent) {
    if (folderPointer?.id !== event.pointerId) return
    const source = draggedFolder
    const drop = source ? folderDropAt(event.clientX, event.clientY) : undefined
    clearFolderDrag()
    if (!source || !drop || disabled()) return
    await move(source, drop)
  }
  return {
    start: startFolderDrag, move: moveFolderPointer, finish: finishFolderDrag, clear: clearFolderDrag,
    get source() { return draggedFolder },
    get preview() { return dragPreview },
    get drop() { return folderDrop },
    get suppressClick() { return suppressFolderClick },
  }
}
