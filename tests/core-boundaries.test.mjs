import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { test } from 'node:test'
const read = (file) => readFile(new URL('../apps/' + file, import.meta.url), 'utf8')

test('Simple Harness keeps the existing desktop profile and uses one icon for Windows setup and removal', async () => {
  const config = JSON.parse(await read('src-tauri/tauri.conf.json'))
  const dev = JSON.parse(await read('src-tauri/dev.windows.json'))
  const { nsis } = JSON.parse(await read('src-tauri/tauri.windows.conf.json')).bundle.windows
  assert.equal(config.productName, 'Simple Harness')
  assert.equal(config.app.windows[0].title, config.productName)
  assert.equal(config.identifier, 'ai.mysimple.desktop')
  assert.equal(dev.app.windows[0].title, config.productName + ' [Bots Next DEV]')
  assert.equal(dev.identifier, 'ai.mysimple.desktop.bots-next')
  assert.notEqual(dev.identifier, config.identifier)
  assert.ok(config.bundle.icon.includes('icons/icon.png'))
  assert.ok(config.bundle.icon.includes('icons/icon.ico'))
  assert.equal(nsis.installerIcon, 'icons/icon.ico')
  assert.equal(nsis.uninstallerIcon, nsis.installerIcon)
  const ico = await readFile(new URL('../apps/src-tauri/icons/icon.ico', import.meta.url))
  const sizes = Array.from({ length: ico.readUInt16LE(4) }, (_, i) => ico[6 + i * 16] || 256)
  for (const size of [16, 32, 48, 256]) assert.ok(sizes.includes(size), 'Missing Windows icon size ' + size)
})

test('desktop shell bundles the isolated core and the offline browser report', async () => {
  const native = await read('src-tauri/src/lib.rs')
  assert.doesNotMatch(native, /release_qa_|release_worker_|qa_workspace|chat::|browser::|screenshots::|video::|skills::|save_app_data/)
  const windows = JSON.parse(await read('src-tauri/tauri.windows.conf.json'))
  assert.deepEqual(windows.bundle.resources, { 'target/agent-runtime/': 'agent-runtime/', 'target/browser-report/': 'browser-report/' })
  assert.doesNotMatch(await read('src/main.ts'), /RecordingControls|ScreenshotSelection/)
})

test('the base settings menu has only core contributions', async () => {
  const { buildSettingsTabs } = await import('../apps/src/extensions/module-settings.ts')
  assert.deepEqual(buildSettingsTabs([]).map(x => x.id), ['general', 'notes', 'models'])
  assert.deepEqual(buildSettingsTabs([], true).map(x => x.id), ['general', 'notes', 'plugins'])
})
