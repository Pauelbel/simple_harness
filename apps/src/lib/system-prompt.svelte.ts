const key = 'simple-harness.system-prompt.v1'
export const defaultSystemPrompt = 'Приложение само сохраняет полезные сведения в общую память всех чатов. Учитывай их в ответах. Статус записи показывает приложение. Не обещай запись и не утверждай, что памяти нет.'
export const promptLimit = 8000

export class SystemPrompt {
  saved = $state(defaultSystemPrompt)
  draft = $state(defaultSystemPrompt)
  error = $state('')
  readOnly = false
  dirty = $derived(this.draft !== this.saved)
  tooLong = $derived(this.draft.length > promptLimit)

  constructor() {
    try {
      this.draft = localStorage.getItem(key)?.trim() || defaultSystemPrompt
      if (!this.tooLong) this.saved = this.draft
    } catch {
      this.readOnly = true
      this.error = 'Не удалось прочитать промпт. Используется исходный текст. Перезапустите приложение.'
      console.error(this.error)
    }
  }

  save() {
    if (this.readOnly || this.tooLong) return
    const value = this.draft.trim() || defaultSystemPrompt
    try {
      localStorage.setItem(key, value === defaultSystemPrompt ? '' : value)
      this.saved = this.draft = value
      this.error = ''
    } catch {
      this.error = 'Не удалось сохранить промпт. Проверьте свободное место и повторите попытку.'
      console.error(this.error)
    }
  }
}
