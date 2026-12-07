import { saveNote } from '../lib/bridge'

export function createNoteDraft(readEditor: () => string | undefined, report: (error: string) => void) {
  let markdown = $state('')
  let savedMarkdown = ''
  let dirty = $state(false)
  let saving = $state(false)
  let pendingSave: Promise<boolean> | undefined
  let saveFailed = $state(false)

  function load(content: string) {
    savedMarkdown = content
    saveFailed = false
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

  async function persist(path: string) {
    if (pendingSave) return pendingSave
    if (!path) return true
    captureDraft()
    if (!dirty) return true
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
      await saveNote(path, content)
      savedMarkdown = content
      saveFailed = false
      captureDraft()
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
    load, persist, updateDraft, captureDraft,
    get content() { return markdown },
    get dirty() { return dirty },
    get saving() { return saving },
    get pendingSave() { return pendingSave },
    get needsAutosave() { return dirty && !saveFailed },
  }
}
