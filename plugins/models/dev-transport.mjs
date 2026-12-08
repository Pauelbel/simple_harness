import { chatReply, listModels, testReply } from './provider.mjs'

const path = '/__msa-dev/models'

export function modelsDevTransport() {
  return {
    name: 'models-dev-transport',
    apply: 'serve',
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        if (request.url !== path) return next()
        void sendResponse(request, response)
      })
    },
  }
}

async function sendResponse(request, response) {
  function json(status, data) {
    response.writeHead(status, {
      'content-type': 'application/json; charset=utf-8',
      'cache-control': 'no-store',
    })
    response.end(JSON.stringify(data))
  }
  const host = request.headers.host ?? ''
  if (request.method !== 'POST' ||
    !/^127\.0\.0\.1:\d+$/.test(host) ||
    request.headers.origin !== 'http://' + host ||
    request.headers['x-msa-dev'] !== 'models' ||
    request.headers['content-type'] !== 'application/json') {
    return json(403, { error: 'Этот вызов доступен только из локального окна разработки.' })
  }
  try {
    let source = ''
    for await (const chunk of request) {
      source += chunk
      if (source.length > 256 * 1024) return json(413, { error: 'Запрос слишком большой.' })
    }
    const input = JSON.parse(source)
    if (typeof input?.server !== 'string' || input.server.length > 256) throw Error('Укажи адрес локального сервера.')
    if (input.action === 'list') return json(200, { data: await listModels(input.server) })
    if (input.action === 'probe') return json(200, { data: await testReply(input.server, input.model) })
    if (input.action === 'reply') return json(200, { data: await chatReply(input.server, input.model, input.messages, input.detailed === true, input.temperature, input.maxTokens) })
    return json(400, { error: 'Неизвестная проверка.' })
  } catch (reason) {
    const message = reason instanceof SyntaxError ? 'Неверный формат запроса.' :
      reason instanceof Error ? reason.message : 'Не удалось проверить модель.'
    return json(400, { error: message })
  }
}
