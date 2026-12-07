import { createPrivateKey, createPublicKey, sign } from 'node:crypto'
import { readFile, writeFile } from 'node:fs/promises'
import { catalogSigningContext, decodePackageCatalog, maxSignedCatalogPayload } from '../plugins/models/plugin-package.ts'

const [inputFile, privateKeyFile, outputFile] = process.argv.slice(2)
if (!inputFile || !privateKeyFile || !outputFile || process.argv.length !== 5) {
  console.error('Usage: node scripts/sign-plugin-catalog.mjs <catalog.json> <ed25519-private.pem> <new-signed-catalog.json>')
  process.exitCode = 1
} else {
  try {
    const payload = await readFile(inputFile)
    if (payload.length > maxSignedCatalogPayload) throw new Error('Входной каталог больше 32 КБ.')
    decodePackageCatalog(JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(payload)))
    const key = createPrivateKey(await readFile(privateKeyFile))
    if (key.asymmetricKeyType !== 'ed25519') throw new Error('Нужен закрытый ключ Ed25519.')
    const signature = sign(null, Buffer.concat([Buffer.from(catalogSigningContext), payload]), key)
    const result = JSON.stringify({ payload: payload.toString('base64'), signature: signature.toString('base64') })
    await writeFile(outputFile, result + '\n', { encoding: 'utf8', flag: 'wx' })
    const publicKey = createPublicKey(key).export({ format: 'jwk' }).x
    console.log('VITE_MSA_PLUGIN_PUBLIC_KEY=' + Buffer.from(publicKey, 'base64url').toString('base64'))
  } catch (reason) {
    console.error(reason instanceof Error ? reason.message : String(reason))
    process.exitCode = 1
  }
}
