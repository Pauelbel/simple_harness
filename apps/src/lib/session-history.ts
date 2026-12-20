import type { Dialogue } from './dialogues.svelte'

export const historyKey = 'simple-harness.dialogues.v3'
export type Project = { id: string; name: string }
type History = { projects: Project[]; chats: Dialogue[]; current: string }

export function projectName(value: string, projects: Project[], except?: string) {
  const name = value.trim()
  if (!name || name.length > 80) throw Error('Введите название проекта до 80 символов.')
  if (projects.some(p => p.id !== except && p.name.toLowerCase() === name.toLowerCase())) {
    throw Error('Проект с таким названием уже есть.')
  }
  return name
}

function check(condition: unknown): asserts condition {
  if (!condition) throw Error('Повреждённая история сеансов.')
}

function checkHistory(data: History) {
  const { projects, chats } = data
  check(Array.isArray(projects) && projects.length && Array.isArray(chats))
  const ids = new Set<string>()
  for (const project of projects) {
    check(typeof project.id === 'string' && project.id && !ids.has(project.id))
    check(typeof project.name === 'string' && project.name.trim())
    ids.add(project.id)
  }
  const seen = new Set<string>()
  for (const chat of chats) {
    check(typeof chat.id === 'string' && chat.id && !seen.has(chat.id) && ids.has(chat.projectId))
    seen.add(chat.id)
    check(typeof chat.draft === 'string' && Array.isArray(chat.images) && Array.isArray(chat.messages))
    check(chat.messages.every(m => m && ['user', 'assistant'].includes(m.role) && typeof m.content === 'string'))
    if (typeof chat.skill !== 'string') chat.skill = 'auto'
    if (chat.lastRun?.status === 'running') chat.lastRun = {status:'interrupted'}
    if (![0.2,0.7,1].includes(chat.temperature ?? 0)) delete chat.temperature
    if (chat.summary && (typeof chat.summary.text !== 'string' || !Number.isSafeInteger(chat.summary.covered)
      || chat.summary.covered < 1 || chat.summary.covered > chat.messages.length)) delete chat.summary
  }
  return data
}

// Only import conversations. Never copy shared legacy facts or permissions to a new session.
export function readHistory(storage: Pick<Storage,'getItem'>): History {
  const raw = storage.getItem(historyKey)
  if (raw !== null) return checkHistory(JSON.parse(raw))
  const previous = storage.getItem('simple-harness.dialogues.v2')
  const source = previous ?? storage.getItem('simple-harness.dialogues.v1')
  const projects: Project[] = [{id:'personal', name:'Личное'}]
  if (source === null) return {projects, chats:[], current:''}
  const saved = JSON.parse(source)
  check(Array.isArray(saved.chats))
  const owners = new Map<string,string>([['', 'personal']])
  if (previous !== null) {
    check(Array.isArray(saved.bots))
    for (const owner of saved.bots) {
      check(typeof owner.id === 'string' && owner.id && !owners.has(owner.id))
      if (owner.archived) { owners.set(owner.id, ''); continue }
      const base = String(owner.title || owner.name || 'Импорт').trim().slice(0,72) || 'Импорт'
      let name = base
      for (let i=2; projects.some(p=>p.name.toLowerCase()===name.toLowerCase()); i++) name = base + ' (' + i + ')'
      const id = 'import-' + owner.id
      projects.push({id, name})
      owners.set(owner.id, id)
    }
  }
  const chats: Dialogue[] = []
  for (const old of saved.chats) {
    const projectId = owners.get(previous === null ? '' : old.botId)
    check(projectId !== undefined)
    if (!projectId) continue
    const { id, messages, images, draft, skill, temperature, summary, lastRun } = old
    chats.push({id, projectId, messages, images, draft, skill, temperature, summary, lastRun})
  }
  return checkHistory({projects, chats, current:saved.current})
}
