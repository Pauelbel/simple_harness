import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'

export async function checkLifecycle({ app, page, executable, held, requests, open, button, invoke, start, stop, sleep }) {
  async function until(predicate, message) {
    const deadline = Date.now() + 15000
    do {
      if (await predicate()) return
      await sleep(100)
    } while (Date.now() < deadline)
    throw Error(message)
  }

  await page.evaluate(async () => {
    const api = window.__TAURI_INTERNALS__
    window.turns = []
    await api.invoke('plugin:event|listen', {
      event: 'agent-progress', target: { kind: 'Any' },
      handler: api.transformCallback(event => window.turns.push(event.payload)),
    })
  })
  const chat = await open('chat')
  await button(chat, 'Новый диалог').click()
  const visible = () => invoke('plugin:window|is_visible', { label: 'main' })
  const show = () => invoke('plugin:window|show', { label: 'main' })
  await show()
  await until(visible, 'The main window could not be shown')

  async function send(prompt) {
    await chat.getByRole('textbox', { name: 'Сообщение' }).fill(prompt)
    await button(chat, 'Отправить').click()
    await until(() => held.has(prompt), 'Model did not receive the requested turn')
    const session = await page.evaluate(() => window.turns.at(-1))
    assert.equal(session.kind, 'started')
    const pid = Number(session.session)
    assert.ok(Number.isSafeInteger(pid) && pid > 0)
    process.kill(pid, 0)
    return pid
  }

  const first = await send('lifecycle-background')
  const live = chat.locator('.answer[aria-busy=true]')
  await live.getByText('Ход рассуждений').click()
  await live.getByText('Уточняю детали').waitFor()
  const stream = held.get('lifecycle-background')
  stream.write('data: {"choices":[{"delta":{"content":"Фоновый "}}]}\n\n')
  await live.getByText('Фоновый', { exact: true }).waitFor()
  await invoke('plugin:window|close', { label: 'main' })
  await until(async () => !(await visible()), 'Closing should hide the main window')
  assert.equal(app.exitCode, null)
  stream.end('data: {"choices":[{"delta":{"content":"ответ"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n')
  await until(() => page.evaluate(() => localStorage.getItem('simple-harness.dialogues.v1')?.includes('Фоновый ответ')),
    'The hidden window lost the result')
  assert.throws(() => process.kill(first, 0), { code: 'ESRCH' })
  const secondInstance = spawn(executable, [], { cwd: process.cwd(), windowsHide: true, stdio: 'ignore' })
  await until(visible, 'Relaunch should restore the first instance')
  await until(() => secondInstance.exitCode !== null, 'A second instance stayed open')
  await chat.getByText('Фоновый ответ', { exact: true }).waitFor()

  const pending = await send('lifecycle-interrupted')
  await invoke('plugin:window|close', { label: 'main' })
  await until(async () => !(await visible()), 'The window did not return to the tray')
  const exited = once(app, 'exit')
  // Same event the tray menu sends to the main window before saving and exiting.
  void invoke('plugin:event|emit_to', {
    target: { kind: 'AnyLabel', label: 'main' }, event: 'exit-requested', payload: null,
  }).catch(() => {})
  await until(() => app.exitCode !== null, 'Full exit stalled on a running agent')
  assert.equal((await exited)[0], 0)
  assert.throws(() => process.kill(pending, 0), { code: 'ESRCH' })
  await until(() => held.get('lifecycle-interrupted').destroyed, 'The local model connection stayed open')
  await stop()
  const before = requests.length
  await start()
  const restored = await open('chat')
  await restored.getByText('Фоновый ответ', { exact: true }).waitFor()
  await restored.getByText('Ход рассуждений').click()
  await restored.getByText('Уточняю детали', { exact: true }).waitFor()
  await sleep(800)
  assert.equal(requests.length, before, 'A previous task ran automatically')
  console.log('Windows lifecycle passed: background reply, restore, full exit, child cleanup and no replay.')
}
