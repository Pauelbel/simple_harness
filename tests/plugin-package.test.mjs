import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { test } from 'node:test'
import { readFile } from 'node:fs/promises'
import { decodePackageCatalog, loadPackageCatalog, loadPluginPackage, packageCatalogUrl, pluginPackageUrl } from '../plugins/models/plugin-package.ts'


const shape = {
  apiVersion: 1, id: 'models', version: '0.1.0',
  settingsTab: { label: 'Модели', description: 'Подключение локального сервера' },
  capabilities: ['models.local'],
}
const payload = JSON.stringify(shape)
const digest = text => createHash('sha256').update(text).digest('hex')
const entry = { id: shape.id, version: shape.version, sha256: digest(payload) }

test('a package is pinned to one versioned release path and is not accepted just by its label', async () => {
  const expectUrl = 'https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/tags/plugin-models-v0.1.0/plugins/models/plugin.json'
  assert.equal(pluginPackageUrl(entry), expectUrl)
  assert.deepEqual(await loadPluginPackage(entry, async (url, options) => {
    assert.equal(url, expectUrl)
    assert.equal(options.redirect, 'error')
    assert.equal(options.credentials, 'omit')
    return new Response(payload)
  }), shape)
  for (const id of ['../models', 'https://example.com/', 'general', 'plugins', 'notes']) {
    assert.throws(() => pluginPackageUrl({ ...entry, id }))
  }
  assert.throws(() => pluginPackageUrl({ ...entry, version: '../../main' }))
})

test('corrupt, mismatched and executable package data is rejected before activation', async () => {
  await assert.rejects(loadPluginPackage(entry, async () => new Response(payload + ' ')), /целостность/)
  const mismatched = JSON.stringify({ ...shape, id: 'memory' })
  await assert.rejects(loadPluginPackage({ ...entry, sha256: digest(mismatched) }, async () => new Response(mismatched)), /идентификатор/)
  const executable = JSON.stringify({ ...shape, execute: 'https://untrusted.invalid/run.js' })
  await assert.rejects(loadPluginPackage({ ...entry, sha256: digest(executable) }, async () => new Response(executable)), /недопустимые поля/)
  const wrongPermission = JSON.stringify({ ...shape, capabilities: ['files.all'] })
  await assert.rejects(loadPluginPackage({ ...entry, sha256: digest(wrongPermission) }, async () => new Response(wrongPermission)), /разрешения/)
  await assert.rejects(loadPluginPackage(entry, async () => new Response(' '.repeat(64 * 1024 + 1))), /слишком большой/)
})
test('the package feed rejects legacy manifests', async () => {
  const modern = await readFile(new URL('../plugins/catalog-v2.json', import.meta.url), 'utf8')
  assert.throws(() => decodePackageCatalog({schemaVersion:1, plugins:[]}), /не поддерживается/)
  assert.deepEqual(decodePackageCatalog(JSON.parse(modern)), [])
  assert.deepEqual(await loadPackageCatalog(async (url, options) => {
    assert.equal(url, packageCatalogUrl)
    assert.match(url, /\/plugins\/catalog-v2\.json$/)
    assert.equal(options.credentials, 'omit')
    assert.equal(options.redirect, 'error')
    return new Response(JSON.stringify({ schemaVersion: 2, plugins: [entry] }))
  }), [entry])
  assert.throws(() => decodePackageCatalog({ schemaVersion: 2, plugins: [entry, entry] }), /повторяется/)
})
