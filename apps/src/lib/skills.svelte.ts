export type Skill = { id: string; name: string; description: string; body: string }
const key = 'simple-harness.skills.v1'

const examples: Skill[] = [
  {
    id: 'example-summary', name: 'Краткий итог',
    description: 'Кратко перескажи текст или выдели главное в заметке.',
    body: 'Сформулируй главную мысль одним предложением. Затем выдели до пяти ключевых пунктов. Сохрани важные цифры, имена и сроки. Если исходного текста нет, попроси его прислать.',
  },
  {
    id: 'example-edit', name: 'Правка текста',
    description: 'Исправь ошибки и опечатки, сохрани стиль автора.',
    body: 'Исправь орфографию, пунктуацию и грамматику. Сохрани смысл, тон, имена, числа и разметку. Верни только исправленный текст. Если текст не приложен, попроси его прислать.',
  },
]

function readSkills(): Skill[] {
  const stored = JSON.parse(localStorage.getItem(key) ?? '[]')
  const legacy = Array.isArray(stored)
  const saved: Skill[] = legacy ? stored : stored?.items
  if (!Array.isArray(saved) || saved.some(s => !s || ['name','description','id','body'].some(k => typeof (s as Record<string, unknown>)[k] !== 'string'))) {
    throw Error('Некорректные навыки')
  }
  // Existing profiles used a plain array. Once edited, the saved list is authoritative.
  if (!legacy) return saved
  const missing = examples.filter(example => !saved.some(item =>
    item.id === example.id || item.name.toLowerCase() === example.name.toLowerCase()))
  return [...saved, ...missing]
}

export function createSkills() {
  let items = $state<Skill[]>([])
  let draft = $state<Skill>()
  let error = $state('')
  try {
    items = readSkills()
  } catch { error = 'Не удалось прочитать сохранённые навыки.' }

  function write(next: Skill[]) {
    if (error) throw Error(error)
    localStorage.setItem(key, JSON.stringify({items: next}))
    items = next
  }

  function save(input: Skill) {
    const name = input.name.trim()
    const body = input.body.trim()
    if (!name || !body || name.length > 60 || body.length > 8000) throw Error('Заполните название и инструкцию.')
    if (items.some(s => s.id !== input.id && s.name.toLowerCase() === name.toLowerCase())) {
      throw Error('Навык с таким названием уже есть.')
    }
    const skill = { id: input.id || crypto.randomUUID(), name, description: input.description.trim(), body }
    write(input.id ? items.map(s => s.id === input.id ? skill : s) : [...items, skill])
  }

  function resolve(id: string, prompt: string) {
    if (id !== 'auto') return items.find(s => s.id === id)
    const query = prompt.toLowerCase().replaceAll('ё', 'е')
    const named = items.find(s => query.includes(s.name.toLowerCase().replaceAll('ё', 'е')))
    if (named) return named
    const terms = new Set(query.match(/[\p{L}\d]{4,}/gu))
    const matches = items.filter(s => {
      const words = s.description.toLowerCase().replaceAll('ё', 'е').match(/[\p{L}\d]{4,}/gu) ?? []
      return new Set(words.filter(word => terms.has(word))).size >= 2
    })
    return matches.length === 1 ? matches[0] : undefined
  }

  return {
    get items() { return items },
    get draft() { return draft },
    set draft(value: Skill | undefined) { draft = value },
    get error() { return error },
    save, resolve, remove: (id: string) => write(items.filter(s => s.id !== id)),
  }
}

export type Skills = ReturnType<typeof createSkills>
