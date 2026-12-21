import { invoke } from '@tauri-apps/api/core'

export interface NoteSummary {
  path: string
  title: string
  excerpt: string
}

interface Library {
  folders: string[]
  notes: NoteSummary[]
  hiddenFolders?: string[]
}

export type HiddenFolder = { folders: string[]; files: string[] }

const demoFolders = ['Идеи', 'Идеи/Проекты', 'Архив']

const demoNotes: Record<string, string> = {
  'Добро пожаловать.md': [
    '# Добро пожаловать',
    '',
    'Заметки можно редактировать прямо здесь. Смотрите [справку по Markdown](https://commonmark.org/help/) или попробуйте встроенный код `notes.md`.',
    '',
    '## Блоки кода',
    '',
    '```python',
    'from pathlib import Path',
    '',
    '# Читаем заметку из локального файла',
    'for note in Path("notes").glob("*.md"):',
    '    print(note.name)',
    '```',
    '',
    '> Чтобы изменить подсветку, выберите язык в заголовке блока.',
    '',
    '## Быстрые клавиши',
    '',
    '| Действие | Клавиши |',
    '| --- | --- |',
    '| Сохранить | `Ctrl+S` |',
    '| Отменить | `Ctrl+Z` |',
    '',
    '- [x] Открыть заметку',
    '- [ ] Попробовать форматирование',
  ].join('\n'),
  'Идеи/Интерфейс.md': '# Интерфейс\n\n- Плавные панели\n- Насыщенные действия\n- Спокойная типографика',
}

function isTauri(): boolean {
  return '__TAURI_INTERNALS__' in window
}

// Match the desktop library preview: the first H1 and 120 non-heading characters.
function demoSummary(path: string, content: string): NoteSummary {
  const title = /^# (.*)$/m.exec(content)?.[1] ?? path.split('/').at(-1)!.replace(/\.md$/i, '')
  const body = content.replace(/^[^\S\r\n]*#.*$/gm, '').trim().replace(/\s+/g, ' ')
  return { path, title, excerpt: body.match(/^.{0,120}/u)?.[0] ?? '' }
}

export async function listLibrary(showHidden = false): Promise<Library> {
  if (isTauri()) return invoke<Library>('list_library', { showHidden })
  const notes = Object.entries(demoNotes).map(([path, content]) => demoSummary(path, content))
  return { folders: [...demoFolders], notes }
}

export function listHiddenFolder(path: string) {
  return invoke<HiddenFolder>('list_hidden_folder', { path })
}

export function readHiddenFile(path: string) {
  return invoke<string>('read_hidden_file', { path })
}

export function getNotesRoot(): Promise<string> {
  return isTauri() ? invoke('get_notes_root') : Promise.resolve('Документы/Simple Harness/notes')
}

export function pickNotesRoot(): Promise<string | null> {
  if (!isTauri()) return Promise.reject('Выбор папки доступен в настольном приложении.')
  return invoke('pick_notes_root')
}

export function setNotesRoot(path: string): Promise<void> {
  return invoke('set_notes_root', { path })
}

export async function readNote(path: string): Promise<string> {
  if (isTauri()) return invoke<string>('read_note', { path })
  return demoNotes[path] ?? ''
}

export async function saveNote(path: string, content: string, expected: string): Promise<NoteSummary> {
  if (isTauri()) return invoke('save_note', { path, content, expected })
  if (demoNotes[path] !== expected) throw new Error('Заметка изменена или удалена.')
  demoNotes[path] = content
  return demoSummary(path, content)
}

export async function deleteNote(path: string): Promise<void> {
  if (isTauri()) return invoke('delete_note', { path })
  delete demoNotes[path]
}

export async function createFolder(title: string, folder: string): Promise<string> {
  if (isTauri()) return invoke<string>('create_folder', { title, folder })
  if (title.trim().startsWith('.')) throw new Error('Для обычной папки выберите имя без точки в начале.')
  if (/[\\/:*?"<>|]/.test(title) || title.endsWith('.')) throw new Error('Введите допустимое имя папки')
  const path = folder ? `${folder}/${title}` : title
  if (demoFolders.includes(path) || Object.hasOwn(demoNotes, path)) {
    throw new Error('Папка с таким именем уже существует')
  }
  demoFolders.push(path)
  return path
}

export function relocatePath(path: string, source: string, destination: string): string {
  return path === source || path.startsWith(source + '/') ? destination + path.slice(source.length) : path
}

export async function moveFolder(path: string, parent: string): Promise<string> {
  if (isTauri()) return invoke<string>('move_folder', { path, parent })
  if (!demoFolders.includes(path) || (parent && !demoFolders.includes(parent))) throw new Error('Папка недоступна')
  if (parent === path || parent.startsWith(path + '/')) throw new Error('Нельзя перенести папку внутрь самой себя')
  const name = path.split('/').at(-1)!
  const destination = parent ? `${parent}/${name}` : name
  if (destination === path) return path
  if (demoFolders.includes(destination) || Object.hasOwn(demoNotes, destination)) throw new Error('Папка с таким именем уже существует')
  for (const [index, folder] of demoFolders.entries()) demoFolders[index] = relocatePath(folder, path, destination)
  for (const [note, content] of Object.entries(demoNotes)) {
    const relocated = relocatePath(note, path, destination)
    if (relocated === note) continue
    demoNotes[relocated] = content
    delete demoNotes[note]
  }
  return destination
}

export async function createNote(title: string, folder: string, content?: string): Promise<NoteSummary> {
  if (isTauri()) return invoke<NoteSummary>('create_note', { title, folder, content })
  if (/[\\/:*?"<>|]/.test(title) || title.endsWith('.')) throw new Error('Введите допустимое имя заметки')
  const path = folder ? `${folder}/${title}.md` : `${title}.md`
  if (Object.hasOwn(demoNotes, path)) throw new Error('Заметка с таким именем уже существует')
  demoNotes[path] = content ?? `# ${title}\n`
  return demoSummary(path, demoNotes[path])
}

export async function updatesEnabled(): Promise<boolean> {
  return isTauri() && invoke<boolean>('updates_enabled')
}

export function checkUpdate(): Promise<string | null> {
  return invoke<string | null>('check_update')
}

export function downloadUpdate(): Promise<void> {
  return invoke('download_update')
}

export function installUpdate(): Promise<void> {
  return invoke('install_update')
}

export async function renameFolder(path: string, title: string): Promise<string> {
  if (isTauri()) return invoke<string>('rename_folder', { path, title })
  if (title.trim().startsWith('.')) throw new Error('Для обычной папки выберите имя без точки в начале.')
  const destination = path.slice(0, path.lastIndexOf('/') + 1) + title
  if (destination === path) return path
  if (demoFolders.includes(destination)) throw new Error('Папка с таким именем уже существует')
  demoFolders.forEach((value, index) => { demoFolders[index] = relocatePath(value, path, destination) })
  for (const [note, content] of Object.entries(demoNotes)) {
    const next = relocatePath(note, path, destination)
    if (next !== note) { demoNotes[next] = content; delete demoNotes[note] }
  }
  return destination
}
export async function trashFolder(path: string): Promise<void> {
  if (isTauri()) return invoke('trash_folder', { path })
  for (let i = demoFolders.length - 1; i >= 0; i--) {
    if (demoFolders[i] === path || demoFolders[i].startsWith(path + '/')) demoFolders.splice(i, 1)
  }
  for (const note of Object.keys(demoNotes)) if (note.startsWith(path + '/')) delete demoNotes[note]
}
export async function renameNote(path: string, title: string): Promise<[NoteSummary, string]> {
  if (isTauri()) return invoke<[NoteSummary, string]>('rename_note', { path, title })
  const destination = path.slice(0, path.lastIndexOf('/') + 1) + title + '.md'
  if (destination !== path && Object.hasOwn(demoNotes, destination)) throw new Error('Заметка с таким именем уже существует')
  const content = demoNotes[path].replace(/^# [^\r\n]*/m, () => '# ' + title)
  if (destination !== path) delete demoNotes[path]
  demoNotes[destination] = content
  return [demoSummary(destination, content), content]
}
