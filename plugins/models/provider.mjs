export const modelPresets = Object.freeze({
  strata: 'http://127.0.0.1:47831/v1',
  ollama: 'http://127.0.0.1:11434/v1',
})

export function localEndpoint(source) {
  const match = /^http:\/\/(127\.0\.0\.1|localhost|\[::1\])(?::([1-9]\d{0,4}))?(?:\/(?:v1\/?)?)?$/i.exec(source.trim())
  if (!match || Number(match[2]) > 65535) throw new Error('Укажи локальный HTTP-адрес Strata или Ollama.')
  const host = match[1].toLowerCase() === 'localhost' ? '127.0.0.1' : match[1]
  return 'http://' + host + (match[2] ? ':' + match[2] : '') + '/v1'
}

async function request(server, path, body) {
  let response
  try {
    response = await fetch(localEndpoint(server) + path, {
      method: body ? 'POST' : 'GET',
      redirect: 'error',
      credentials: 'omit',
      signal: AbortSignal.timeout(body ? 60000 : 8000),
      headers: body ? { 'content-type': 'application/json' } : {},
      body: body && JSON.stringify(body),
    })
  } catch (reason) {
    if (reason?.name === 'TimeoutError') throw new Error('Локальная модель не ответила вовремя.')
    if (reason?.message?.startsWith('Укажи')) throw reason
    throw new Error('Не удалось связаться с локальным сервером. Проверь, что он запущен.')
  }
  if (!response.ok) {
    await response.body?.cancel()
    throw new Error('Локальный сервер вернул HTTP ' + response.status + '.')
  }
  if (!response.body) throw new Error('Сервер вернул пустой ответ.')
  const reader = response.body.getReader()
  const decoder = new TextDecoder('utf-8', { fatal: true })
  let source = '', bytes = 0
  try {
    for (;;) {
      const { done, value } = await reader.read()
      if (done) break
      bytes += value.byteLength
      if (bytes > 256 * 1024) throw new Error('Ответ локального сервера слишком большой.')
      source += decoder.decode(value, { stream: true })
    }
    source += decoder.decode()
    try { return JSON.parse(source) }
    catch { throw new Error('Сервер вернул ответ не в формате JSON.') }
  } finally { await reader.cancel().catch(() => undefined) }
}

export async function listModels(server) {
  const result = await request(server, '/models')
  if (!Array.isArray(result?.data)) throw new Error('Сервер не вернул список моделей.')
  return [...new Set(result.data
    .map(item => item?.id)
    .filter(id => typeof id === 'string' && id.trim() && id.length <= 160))].slice(0, 100)
}

export async function testReply(server, model) {
  if (typeof model !== 'string' || !model.trim() || model.length > 160) throw new Error('Выбери модель для проверки.')
  const send = max_tokens => request(server, '/chat/completions', {
    model, stream: false, max_tokens, messages: [{ role: 'user', content: 'Ответь одним словом: готово.' }],
  })
  // Match the Windows probe for models that spend the initial budget on reasoning.
  let choice = (await send(256))?.choices?.[0]
  if (choice?.finish_reason === 'length' && !String(choice.message?.content ?? '').trim()) {
    choice = (await send(1024))?.choices?.[0]
  }
  return parseAnswer(choice?.message, true).content.slice(0, 500)
}
export async function chatReply(server, model, input, detailed = false, temperature, maxTokens) {
  if (typeof model !== 'string' || !model.trim() || model.length > 160) throw new Error('Выбери модель в настройках.')
  if (!Array.isArray(input) || input.length === 0 || input.length > 36 ||
    !input.every(item => item && ['user', 'assistant', 'system'].includes(item.role) &&
      typeof item.content === 'string') ||
    input.reduce((count, item) => count + item.content.length, 0) > 96_000 ||
    input.at(-1).role !== 'user') throw new Error('Нет сообщения пользователя или история слишком длинная.')
  if (temperature !== undefined && ![0.2, 0.7, 1].includes(temperature)) throw new Error('Выберите уровень температуры.')
  if (maxTokens !== undefined && (!Number.isInteger(maxTokens) || maxTokens < 64 || maxTokens > 4096)) throw new Error('Некорректный лимит генерации.')
  const messages = input.map(({ role, content }) => ({ role, content }))
  const result = await request(server, '/chat/completions', { model, stream: false, max_tokens: maxTokens ?? (detailed ? 4096 : 1024), messages, temperature })
  return parseAnswer(result?.choices?.[0]?.message, detailed)
}

function parseAnswer(message, detailed) {
  let content = message?.content
  let reasoning = [message?.reasoning_content, message?.reasoning, message?.thinking]
    .find(value => typeof value === 'string' && value.trim())
  if (detailed && typeof content === 'string' && content.trimStart().startsWith('<think>')) {
    const match = /^\s*<think>([\s\S]*?)<\/think>([\s\S]*)$/u.exec(content)
    if (!match) throw Error('Модель остановилась до итогового ответа.')
    reasoning ||= match[1]
    content = match[2]
  }
  if (typeof content !== 'string' || !content.trim()) throw new Error('Модель не вернула текст ответа.')
  if (detailed) return { content: content.trim(), reasoning: reasoning?.trim().slice(0, 24000) }
  return content.trim()
}
