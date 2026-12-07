import assert from 'node:assert/strict'
import { generateKeyPairSync, sign } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { mkdtemp, readFile, rmdir, unlink, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { fileURLToPath } from 'node:url'
import { test } from 'node:test'
import { catalogSigningContext, loadSignedPackageCatalog, signedPackageCatalogUrl } from '../plugins/models/plugin-package.ts'

const keyPair = generateKeyPairSync('ed25519')
const publicKey = Buffer.from(keyPair.publicKey.export({ format: 'jwk' }).x, 'base64url').toString('base64')
const valid = Buffer.from('{"schemaVersion":2,"plugins":[]}\n')
const signingKey = keyPair.privateKey
const script = fileURLToPath(new URL('../scripts/sign-plugin-catalog.mjs', import.meta.url))

test('the release utility produces a verifiable catalog without overwriting existing files', async t => {
  const temp = await mkdtemp(join(tmpdir(), 'msa-signed-catalog-'))
  const files = ['catalog.json', 'test-private.pem', 'catalog.signed.json'].map(name => join(temp, name))
  t.after(async () => {
    await Promise.all(files.map(path => unlink(path).catch(e => { if (e.code !== 'ENOENT') throw e })))
    await rmdir(temp)
  })
  await writeFile(files[0], valid)
  await writeFile(files[1], signingKey.export({ type: 'pkcs8', format: 'pem' }), { mode: 0o600 })
  const run = () => spawnSync(process.execPath, [script, ...files], { encoding: 'utf8' })
  const generated = run()
  assert.equal(generated.status, 0, generated.stderr)
  assert.equal(generated.stdout.trim(), 'VITE_MSA_PLUGIN_PUBLIC_KEY=' + publicKey)
  const envelope = await readFile(files[2], 'utf8')
  assert.deepEqual(await loadSignedPackageCatalog(publicKey, async (url, options) => {
    assert.equal(url, signedPackageCatalogUrl)
    assert.equal(options.credentials, 'omit')
    assert.equal(options.redirect, 'error')
    return new Response(envelope)
  }), [])
  assert.notEqual(run().status, 0)
  assert.equal(await readFile(files[2], 'utf8'), envelope)
})

test('missing keys never fetch, altered bytes or cross-context signatures fail, and signed invalid schemas stay invalid', async () => {
  let fetches = 0
  await assert.rejects(loadSignedPackageCatalog(undefined, async () => { fetches++; return new Response() }), /доверенный ключ/)
  assert.equal(fetches, 0)
  const sig = sign(null, Buffer.concat([Buffer.from(catalogSigningContext), valid]), signingKey).toString('base64')
  const bad = Buffer.from('{"schemaVersion":1,"plugins":[]}')
  const response = (bytes, signature) => async () => new Response(JSON.stringify({ payload: bytes.toString('base64'), signature }))
  await assert.rejects(loadSignedPackageCatalog(publicKey, response(bad, sig)), /подпись/)
  await assert.rejects(loadSignedPackageCatalog(publicKey, response(valid, sign(null, valid, signingKey).toString('base64'))), /подпись/)
  const badSig = sign(null, Buffer.concat([Buffer.from(catalogSigningContext), bad]), signingKey).toString('base64')
  await assert.rejects(loadSignedPackageCatalog(publicKey, response(bad, badSig)), /Формат каталога/)
})
