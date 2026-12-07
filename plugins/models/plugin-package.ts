const repo = 'https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/tags/'
const reserved = new Set(['general', 'notes', 'plugins'])
const supported: Readonly<Record<string, readonly string[]>> = Object.freeze({ models: ['models.local'], chat: ['chat.history'], memory: ['memory.local'] })
const maxBytes = 64 * 1024
export const packageCatalogUrl = 'https://raw.githubusercontent.com/Pauelbel/simple_harness/refs/heads/master/plugins/catalog-v2.json'

export const signedPackageCatalogUrl = packageCatalogUrl.replace(/\.json$/, '.signed.json')
export const catalogSigningContext = 'my-simple-ai:plugin-catalog:v2\0'
export const maxSignedCatalogPayload = 32 * 1024

function exactly(value: unknown, keys: string[]): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key))
}

function plain(value: unknown, length: number): value is string {
  return typeof value === 'string' && value.trim().length > 0 && value.length <= length &&
    !/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/u.test(value)
}

export type PackageEntry = { id: string; version: string; sha256: string }

type PluginDescriptor = { apiVersion: 1; id: string; version: string; settingsTab: { label: string; description: string }; capabilities: string[] }

function isPackageEntry(entry: unknown): entry is PackageEntry {
  if (!exactly(entry, ['id', 'version', 'sha256']) ||
    typeof entry.id !== 'string' || reserved.has(entry.id) || !/^[a-z][a-z0-9-]{0,39}$/.test(entry.id) ||
    !Object.hasOwn(supported, entry.id) || typeof entry.version !== 'string' ||
    !/^(0|[1-9]\d{0,3})(\.(0|[1-9]\d{0,3})){2}$/.test(entry.version) ||
    typeof entry.sha256 !== 'string' || !/^[a-f0-9]{64}$/.test(entry.sha256)) {
    return false
  }
  return true
}

export function pluginPackageUrl(entry: unknown) {
  if (!isPackageEntry(entry)) throw new Error('В каталоге указан недопустимый идентификатор или версия пакета.')
  return repo + 'plugin-' + entry.id + '-v' + entry.version + '/plugins/' + entry.id + '/plugin.json'
}

function validate(data: unknown, entry: PackageEntry): PluginDescriptor {
  if (!exactly(data, ['apiVersion', 'id', 'version', 'settingsTab', 'capabilities'])) throw new Error('В пакете недопустимые поля.')
  if (data.apiVersion !== 1) throw new Error('Версия интерфейса плагинов не поддерживается.')
  if (data.id !== entry.id || data.version !== entry.version) throw new Error('Неверный идентификатор или версия плагина.')
  if (!exactly(data.settingsTab, ['label', 'description']) ||
    !plain(data.settingsTab.label, 48) || !plain(data.settingsTab.description, 240)) {
    throw new Error('Не задано понятное описание вкладки плагина.')
  }
  const permissions = supported[entry.id]
  const capabilities = data.capabilities
  if (!Array.isArray(capabilities) || capabilities.length !== permissions.length ||
    !permissions.every(permission => capabilities.includes(permission))) {
    throw new Error('Пакет запрашивает неподдерживаемые разрешения.')
  }
  return { apiVersion: 1, id: entry.id, version: entry.version,
    settingsTab: { label: data.settingsTab.label, description: data.settingsTab.description }, capabilities: [...permissions] }
}

async function readBounded(response: Response) {
  if (!response.ok || !response.body) throw new Error('Не удалось получить данные о плагинах.')
  const reader = response.body.getReader()
  const chunks: Uint8Array[] = []
  let length = 0
  try {
    for (;;) {
      const { value, done } = await reader.read()
      if (done) break
      length += value.byteLength
      if (length > maxBytes) throw new Error('Пакет плагина слишком большой.')
      chunks.push(value)
    }
  } finally { await reader.cancel().catch(() => undefined) }
  const bytes = new Uint8Array(length)
  let offset = 0
  for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.byteLength }
  return bytes
}

function decodeJson(bytes: Uint8Array<ArrayBuffer>): unknown {
  try { return JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes)) }
  catch { throw new Error('Плагин или каталог не содержит корректный JSON.') }
}

export function decodePackageCatalog(data: unknown): PackageEntry[] {
  if (!exactly(data, ['schemaVersion', 'plugins']) || data.schemaVersion !== 2 ||
      !Array.isArray(data.plugins) || data.plugins.length > 24) {
    throw new Error('Формат каталога пакетов не поддерживается.')
  }
  const ids = new Set()
  return data.plugins.map((entry: unknown) => {
    if (!isPackageEntry(entry)) throw new Error('В каталоге указан недопустимый идентификатор или версия пакета.')
    if (ids.has(entry.id)) throw new Error('Плагин повторяется в каталоге.')
    ids.add(entry.id)
    return { id: entry.id, version: entry.version, sha256: entry.sha256 }
  })
}

export async function loadPackageCatalog(fetchCatalog = fetch) {
  const response = await fetchCatalog(packageCatalogUrl, {
    credentials: 'omit', redirect: 'error', signal: AbortSignal.timeout(10000), cache: 'no-cache',
  })
  return decodePackageCatalog(decodeJson(await readBounded(response)))
}

function readBase64(value: unknown, limit: number, message: string) {
  if (typeof value !== 'string' || value.length > Math.ceil(limit / 3) * 4 ||
      !/^[A-Za-z0-9+/]+={0,2}$/.test(value)) throw new Error(message)
  let decoded: string
  try { decoded = atob(value) } catch { throw new Error(message) }
  if (decoded.length > limit || btoa(decoded) !== value) throw new Error(message)
  return Uint8Array.from(decoded, char => char.charCodeAt(0))
}

export async function loadSignedPackageCatalog(publicKey: unknown, fetchCatalog = fetch) {
  const keyError = 'Не настроен доверенный ключ каталога плагинов.'
  const publicBytes = readBase64(publicKey, 32, keyError)
  if (publicBytes.length !== 32) throw new Error(keyError)
  let key: CryptoKey
  try { key = await crypto.subtle.importKey('raw', publicBytes, 'Ed25519', false, ['verify']) }
  catch { throw new Error('Не удалось загрузить ключ подписи каталога плагинов.') }

  const response = await fetchCatalog(signedPackageCatalogUrl, {
    credentials: 'omit', redirect: 'error', signal: AbortSignal.timeout(10000), cache: 'no-cache',
  })
  const envelope = decodeJson(await readBounded(response))
  if (!exactly(envelope, ['payload', 'signature'])) throw new Error('Некорректный формат подписанного каталога.')
  const payload = readBase64(envelope.payload, maxSignedCatalogPayload, 'Некорректные данные подписанного каталога.')
  const signatureError = 'Не удалось проверить подпись каталога плагинов.'
  const signature = readBase64(envelope.signature, 64, signatureError)
  const context = new TextEncoder().encode(catalogSigningContext)
  const message = new Uint8Array(context.length + payload.length)
  message.set(context)
  message.set(payload, context.length)
  if (signature.length !== 64 || !await crypto.subtle.verify('Ed25519', key, signature, message)) throw new Error(signatureError)
  return decodePackageCatalog(decodeJson(payload))
}

export async function loadPluginPackage(entry: PackageEntry, fetchPackage = fetch) {
  const response = await fetchPackage(pluginPackageUrl(entry), {
    credentials: 'omit', redirect: 'error', signal: AbortSignal.timeout(10000),
  })
  const bytes = await readBounded(response)
  const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))
  const hex = Array.from(digest, byte => byte.toString(16).padStart(2, '0')).join('')
  if (hex !== entry.sha256) throw new Error('Не удалось проверить целостность пакета.')
  return validate(decodeJson(bytes), entry)
}
