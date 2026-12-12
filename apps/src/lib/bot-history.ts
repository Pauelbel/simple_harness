// Holds bot ownership and upgrades legacy history without overwriting the old storage key.
import { budgetFor, type BudgetTuning } from './context-budget.ts'
import { validAvatar, type BotAvatar } from './bot-avatar.ts'
export const botHistoryKey = 'simple-harness.dialogues.v2'
export const legacyHistoryKey = 'simple-harness.dialogues.v1'
export type BotFields = { name: string; title: string; description: string; avatar?:BotAvatar; consultantId?:string }
export type Bot = BotFields & { id: string; registeredChatId?: string; archived?:boolean; promptVersions?:string[]; modelId?: string; contextWindow?:number; providerWindow?:number; tuning?:BudgetTuning; memoryEnabled: boolean }

export function botFields(input: BotFields): BotFields {
  const name = input.name.trim(), title = input.title.trim(), description = input.description.trim()
  if (!name || !title || !description || name.length > 64 || title.length > 80 || description.length > 4000) {
    throw Error('Заполните имя (до 64), заголовок (до 80) и описание (до 4000 символов).')
  }
  return {name, title, description, ...(input.consultantId ? {consultantId:input.consultantId} : {}), ...(input.avatar ? {avatar:validAvatar(input.avatar)} : {})}
}

type StoredChat = {id:string; botId:string; draft:string; images:unknown[]; messages:{role:string;content:string}[]}
function checkChats(chats: unknown): asserts chats is StoredChat[] {
  if (!Array.isArray(chats) || chats.some(c => !c || typeof c.id !== 'string' || typeof c.draft !== 'string' ||
      !Array.isArray(c.images) || !Array.isArray(c.messages) || c.messages.some((m: StoredChat['messages'][number]) =>
        !m || !['user','assistant'].includes(m.role) || typeof m.content !== 'string')) ||
      new Set(chats.map(c => c.id)).size !== chats.length) throw Error('Повреждённая история')
}
export function readBotHistory(storage: Pick<Storage,'getItem'>): {bots:Bot[]; chats:StoredChat[]; current:string} {
  const raw = storage.getItem(botHistoryKey)
  if (raw !== null) {
    const saved = JSON.parse(raw)
    const bots: Bot[] = saved.bots
    checkChats(saved.chats)
    if (!Array.isArray(bots) || bots.some(b => !b || typeof b.id !== 'string' || !b.id ||
        typeof b.name !== 'string' || typeof b.title !== 'string' || typeof b.description !== 'string' ||
        (b.archived !== undefined && typeof b.archived !== 'boolean') ||
        (b.modelId !== undefined && typeof b.modelId !== 'string') || typeof b.memoryEnabled !== 'boolean' || [b.contextWindow,b.providerWindow].some(n => n !== undefined && (!Number.isSafeInteger(n) || n < 1024 || n > 131072))) ||
        new Set(bots.map(b => b.id)).size !== bots.length ||
        saved.chats.some((c:StoredChat) => c.botId !== '' && !bots.some(b => b.id === c.botId))) throw Error('Повреждённые данные ботов')
    for (const bot of bots) budgetFor(bot.contextWindow,bot.providerWindow,bot.tuning)
    return {bots:bots.map(bot=>({...bot, avatar:validAvatar(bot.avatar)})), chats:saved.chats, current:typeof saved.current === 'string' ? saved.current : ''}
  }
  const legacy = storage.getItem(legacyHistoryKey)
  if (legacy === null) return {bots:[],chats:[],current:''}
  const saved = JSON.parse(legacy)
  checkChats(saved.chats)
  const chats = saved.chats
  if (!chats.some((c:StoredChat & {skill?:string;temperature?:number}) => c.draft || c.images.length || c.messages.length || c.temperature !== undefined || (c.skill && c.skill !== 'auto'))) return {bots:[],chats:[],current:''}
  return {bots:[], chats:chats.map((c:StoredChat) => ({...c,botId:''})), current:saved.current}
}
