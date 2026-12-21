import { saveNote, type NoteSummary } from '../lib/bridge'

export function createNoteDraft(
  readEditor: () => string | undefined,
  report: (error: string) => void,
  onSaved: (summary: NoteSummary) => void,
) {
  let markdown = $state('')
  let savedMarkdown = ''
  let dirty = $state(false)
  let saving = $state(false)
  let pendingSave: Promise<boolean> | undefined
  let saveFailed = $state(false)
  let conflict = $state(false)

  function load(content: string) {
    savedMarkdown = content
    saveFailed = false
    conflict = false
    updateDraft(content)
  }

  function updateDraft(content: string) {
    if (content !== markdown) saveFailed = false
    markdown = content
    dirty = content !== savedMarkdown
  }

  function captureDraft() {
    updateDraft(readEditor() ?? markdown)
  }

  // The editor may have received keystrokes while the file was being read.
  // Only rebuild it when a clean document really changed.
  function reconcile(disk: string | undefined) {
    captureDraft()
    conflict = dirty && disk !== savedMarkdown && disk !== markdown
    if (conflict || disk === savedMarkdown) return false
    const changed = disk !== markdown
    load(disk ?? '')
    return changed
  }

  function markSaved(content: string) {
    savedMarkdown = content
    saveFailed = false
    conflict = false
    captureDraft()
  }

  async function persist(path: string) {
    if (pendingSave) return pendingSave
    if (!path) return true
    captureDraft()
    if (!dirty) return true
    if (conflict) return false
    const write = writeDraft(path, markdown)
    pendingSave = write
    try {
      return await write
    } finally {
      pendingSave = undefined
    }
  }

  async function writeDraft(path: string, content: string) {
    try {
      saving = true
      report('')
      const summary = await saveNote(path, content, savedMarkdown)
      markSaved(content)
      onSaved(summary)
      return !dirty
    } catch (error) {
      saveFailed = markdown === content
      report(error instanceof Error ? error.message : String(error))
      return false
    } finally {
      saving = false
    }
  }

  return {
    load, persist, updateDraft, captureDraft, reconcile, markSaved,
    get content() { return markdown },
    get dirty() { return dirty },
    get conflict() { return conflict },
    get saving() { return saving },
    get pendingSave() { return pendingSave },
    get needsAutosave() { return dirty && !saveFailed && !conflict },
  }
}
