export type Entry = { kind: 'note' | 'folder'; path: string }

function readList(key: string): string[] {
  try {
    const values: unknown = JSON.parse(localStorage.getItem(key) ?? '[]')
    if (Array.isArray(values)) return values.filter(item => typeof item === 'string')
  } catch { /* Preferences are optional. */ }
  return []
}

export function createLibraryPreferences() {
  let libraryRoot = ''
  let pinsStorageKey = ''
  let pinnedNotes = $state(new Set<string>())
  let pinnedFolders = $state(new Set<string>())
  let folderOrder = $state<string[]>([])

  function load(root: string) {
    libraryRoot = root
    pinsStorageKey = 'my-simple-ai.pinned-notes:' + root
    pinnedNotes = new Set(readList(pinsStorageKey))
    pinnedFolders = new Set(readList('my-simple-ai.pinned-folders:' + root))
    folderOrder = readList('my-simple-ai.folder-order:' + root)
  }

  function setNotePinned(path: string, pinned: boolean) {
    const next = new Set(pinnedNotes)
    if (pinned) next.add(path)
    else next.delete(path)
    savePinnedNotes(next)
  }

  function savePinnedNotes(next: Set<string>) {
    pinnedNotes = next
    try {
      if (pinsStorageKey) localStorage.setItem(pinsStorageKey, JSON.stringify([...next]))
    } catch {
      // Keep the current session's pins if storage is unavailable.
    }
  }

  function savePinnedFolders(next: Set<string>) {
    pinnedFolders = next
    try {
      if (libraryRoot) localStorage.setItem('my-simple-ai.pinned-folders:' + libraryRoot, JSON.stringify([...next]))
    } catch {
      // Keep the current session's pins if storage is unavailable.
    }
  }

  function isEntryPinned(entry: Entry) {
    return (entry.kind === 'folder' ? pinnedFolders : pinnedNotes).has(entry.path)
  }

  function toggleEntryPin(entry: Entry) {
    if (entry.kind === 'note') {
      setNotePinned(entry.path, !isEntryPinned(entry))
      return
    }
    const next = new Set(pinnedFolders)
    if (!next.delete(entry.path)) next.add(entry.path)
    savePinnedFolders(next)
  }


  function saveOrder(order: string[]) {
    folderOrder = order
    if (!libraryRoot) return true
    try { localStorage.setItem('my-simple-ai.folder-order:' + libraryRoot, JSON.stringify(order)) }
    catch { return false }
    return true
  }

  return {
    load, saveOrder, savePinnedNotes, savePinnedFolders, toggleEntryPin, isEntryPinned,
    get pinnedNotes() { return pinnedNotes },
    get pinnedFolders() { return pinnedFolders },
    get order() { return folderOrder },
  }
}
