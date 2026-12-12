// Opt-in check against installed Microsoft Edge, without rebuilding Tauri.
// From the repository root: node --test tests/edge-offline-local.mjs
import assert from 'node:assert/strict'
import {spawnSync} from 'node:child_process'
import {copyFileSync, mkdtempSync, realpathSync, rmSync, statSync, writeFileSync} from 'node:fs'
import {createRequire} from 'node:module'
import {tmpdir} from 'node:os'
import {dirname, join} from 'node:path'
import {test} from 'node:test'
import {fileURLToPath} from 'node:url'

test('installed Edge renders offline snapshots in two clean profiles and still reads queue reports', {
  timeout: 85000,
}, t => {
  const temp = realpathSync(tmpdir())
  const work = mkdtempSync(join(temp, 'simple-harness-edge-fixture-'))
  t.after(() => {
    const resolved = realpathSync(work)
    if (resolved === work && dirname(resolved) === temp) {
      rmSync(resolved, {recursive: true, force: true, maxRetries: 3, retryDelay: 100})
    }
  })
  const helper = join(work, 'browser-report.cjs')
  copyFileSync(fileURLToPath(new URL('../apps/src-tauri/browser-report.cjs', import.meta.url)), helper)
  const playwright = createRequire(new URL('../apps/package.json', import.meta.url)).resolve('playwright-core')
  writeFileSync(join(work, 'playwright-core.js'), 'module.exports = require(' + JSON.stringify(playwright) + ');')
  function run(profile, mode, input) {
    const result = spawnSync(process.execPath, [helper, profile, mode], {
      input, timeout: 26000, windowsHide: true, maxBuffer: 1048576,
    })
    assert.ifError(result.error)
    assert.equal(result.signal, null)
    assert.equal(result.status, 0, 'Edge helper exit: ' + result.status + ' ' + result.stderr.toString().slice(0, 250))
    assert.ok(statSync(profile).isDirectory(), 'Expected a separate on-disk browser profile')
    return result.stdout
  }
  const first = run(join(work, 'profile-a'), '--snapshot', Buffer.from('Offline A: <b>literal</b> & text'))
  const second = run(join(work, 'profile-b'), '--snapshot', Buffer.from('Offline B: a separate snapshot'))
  for (const png of [first, second]) {
    assert.ok(png.length > 1000)
    assert.equal(png.subarray(0, 8).toString('hex'), '89504e470d0a1a0a')
    assert.ok(png.readUInt32BE(16) > 0 && png.readUInt32BE(20) > 0)
  }
  assert.ok(!first.equals(second), 'The snapshots must reflect different input')
  assert.equal(run(join(work, 'profile-report'), '17').toString('utf8'), '17')
})
