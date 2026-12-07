import assert from 'node:assert/strict'
import { test } from 'node:test'
import { buildSettingsTabs, readModuleRegistry, pluginUpdates, applyCatalogPlugin } from '../apps/src/extensions/module-settings.ts'

const raw = { schemaVersion: 1, id: 'demo', label: 'Демо', description: 'Пробный пакет', setting: { label: 'Показывать подсказку', default: true } }
test('settings-only packages have a closed schema and cannot install actions or reserve core tabs', () => {
  const parse = manifest => readModuleRegistry(JSON.stringify([{ manifest, installed: true, value: true }]))
  assert.equal(parse(raw)[0].manifest.id, 'demo')
  for (const invalid of [{ script: 'ignored' }, { id: '../anywhere' }, { id: 'general' }, { schemaVersion: 2 }]) {
    assert.throws(() => parse({ ...raw, ...invalid }))
  }
})
test('uninstall hides a settings tab, reinstall preserves the module preference', () => {
  const installed = applyCatalogPlugin([], { version:'1.0.0', manifest:raw })
  assert.deepEqual(buildSettingsTabs(installed).map(x => x.id), ['general', 'notes', 'models', 'demo'])
  const disabled = installed.map(entry => ({ ...entry, installed: false, value: false }))
  assert.deepEqual(buildSettingsTabs(disabled).map(x => x.id), ['general', 'notes', 'models'])
  const restored = applyCatalogPlugin(readModuleRegistry(JSON.stringify(disabled)), { version:'1.0.0', manifest:raw })
  assert.equal(restored[0].value, false)
  assert.deepEqual(buildSettingsTabs(restored).map(x => x.id), ['general', 'notes', 'models', 'demo'])
})

test('new versions update installed plugins only and preserve preferences', () => {
  const one = { version: '1.9.0', manifest: raw }
  const two = { version: '1.10.0', manifest: { ...raw, label: 'Демо 2' } }
  const installed = applyCatalogPlugin([], one).map(entry => ({ ...entry, value: false }))
  assert.equal(pluginUpdates(installed, [two]).length, 1)
  assert.equal(pluginUpdates(installed.map(entry => ({ ...entry, installed: false })), [two]).length, 0)
  assert.deepEqual(readModuleRegistry(JSON.stringify(installed)), installed)
  const updated = applyCatalogPlugin(installed, two)
  assert.equal(updated[0].value, false)
  assert.equal(updated[0].manifest.label, 'Демо 2')
  assert.throws(() => applyCatalogPlugin(updated, one))
  assert.equal(pluginUpdates(updated, [two]).length, 0)
})
