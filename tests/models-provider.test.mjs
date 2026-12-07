import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { test } from 'node:test'
import { chatReply, listModels, testReply, localEndpoint } from '../plugins/models/provider.mjs'

test('only explicit local HTTP origins are accepted', () => {
  assert.equal(localEndpoint('http://localhost:47831/v1/'), 'http://127.0.0.1:47831/v1')
  for (const url of [
    'https://example.com/v1', 'http://192.168.1.1:1234/v1',
    'http://127.0.0.1:1/path', 'http://user:pw@127.0.0.1/v1',
    'http://127.0.0.1/v1?x=1', 'http://127.1/v1',
  ]) assert.throws(() => localEndpoint(url))
})

test('discovering a model is different from generating a reply, and generation can be retried', async t => {
  let tries = 0
  let seen
  const server = createServer(async (req, res) => {
    res.setHeader('content-type', 'application/json')
    if (req.url === '/v1/models') return res.end(JSON.stringify({ data: [{ id: 'swift' }, { id: 'swift' }, { id: 'other' }] }))
    if (req.url !== '/v1/chat/completions') { res.statusCode = 404; return res.end('{}') }
    const chunks = []
    for await (const chunk of req) chunks.push(chunk)
    seen = JSON.parse(Buffer.concat(chunks).toString())
    if (++tries === 1) { res.statusCode = 502; return res.end('{}') }
    res.end(JSON.stringify({ choices: [{ message: { content: 'Готово' } }] }))
  })
  t.after(() => new Promise(resolve => server.close(resolve)))
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
  const url = 'http://127.0.0.1:' + server.address().port
  assert.deepEqual(await listModels(url), ['swift', 'other'])
  await assert.rejects(testReply(url, 'swift'), /HTTP 502/)
  assert.equal(await testReply(url, 'swift'), 'Готово')
  assert.equal(seen.model, 'swift')
  assert.deepEqual(seen.messages, [{ role: 'user', content: 'Ответь одним словом: готово.' }])
})
test('redirects are not followed, and invalid or empty responses are clear errors', async t => {
  let redirected = 0
  let mode = 'redirect'
  const destination = createServer((_req, res) => { redirected++; res.end('{}') })
  const server = createServer((_req, res) => {
    res.setHeader('content-type', 'application/json')
    if (mode === 'redirect') {
      res.writeHead(307, { location: 'http://127.0.0.1:' + destination.address().port + '/unexpected' })
      return res.end()
    }
    if (mode === 'invalid') return res.end('not json')
    if (mode === 'large') return res.end(' '.repeat(256 * 1024 + 1))
    if (mode === 'wrongShape') return res.end('{}')
    res.end(JSON.stringify({ choices: [{ message: { content: '   ' } }] }))
  })
  t.after(() => Promise.all([destination, server].map(item => new Promise(resolve => item.close(resolve)))))
  await Promise.all([destination, server].map(item => new Promise(resolve => item.listen(0, '127.0.0.1', resolve))))
  const url = 'http://127.0.0.1:' + server.address().port
  await assert.rejects(listModels(url), /Не удалось связаться/)
  assert.equal(redirected, 0)
  mode = 'invalid'
  await assert.rejects(listModels(url), /не в формате JSON/)
  mode = 'large'
  await assert.rejects(listModels(url), /слишком большой/)
  mode = 'wrongShape'
  await assert.rejects(listModels(url), /не вернул список/)
  mode = 'empty'
  await assert.rejects(testReply(url, 'swift'), /не вернула текст/)
})
test('chat requests require a user message and do not forward extra fields', async t => {
  let payload
  const server = createServer(async (req, res) => {
    const chunks = []
    for await (const chunk of req) chunks.push(chunk)
    payload = JSON.parse(Buffer.concat(chunks).toString())
    res.end('{"choices":[{"message":{"content":"Ответ"}}]}')
  })
  t.after(() => new Promise(resolve => server.close(resolve)))
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
  const url = 'http://127.0.0.1:' + server.address().port
  await assert.rejects(chatReply(url, 'swift', [{ role: 'system', content: 'нет запроса' }]), /Нет сообщения/)
  assert.equal(payload, undefined)
  assert.equal(await chatReply(url, 'swift', [{ role: 'user', content: 'Вопрос', tool: 'не отправлять' }]), 'Ответ')
  assert.deepEqual(payload.messages, [{ role: 'user', content: 'Вопрос' }])
  assert.ok(!Object.hasOwn(payload, 'temperature'))
  for (const temperature of [0.2, 0.7, 1]) {
    await chatReply(url, 'swift', payload.messages, true, temperature)
    assert.equal(payload.temperature, temperature)
  }
  await assert.rejects(chatReply(url, 'swift', payload.messages, true, 12), /температур/i)
})

test('probe allows reasoning time but only a final answer is a successful check', async t => {
  const limits = []
  let answer = true
  const server = createServer(async (req, res) => {
    const chunks = []
    for await (const chunk of req) chunks.push(chunk)
    const { max_tokens } = JSON.parse(Buffer.concat(chunks).toString())
    limits.push(max_tokens)
    const complete = answer && limits.length === 2
    res.end(JSON.stringify({choices:[{
      finish_reason: complete ? 'stop' : 'length',
      message: {content:complete ? '<think>...</think>Готово' : '', reasoning_content:'...'},
    }]}))
  })
  t.after(() => new Promise(resolve => server.close(resolve)))
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
  const url = 'http://127.0.0.1:' + server.address().port
  assert.equal(await testReply(url,'slow'),'Готово')
  answer = false
  await assert.rejects(testReply(url,'slow'), /не вернула текст/)
  assert.deepEqual(limits,[256,1024,256,1024])
})
