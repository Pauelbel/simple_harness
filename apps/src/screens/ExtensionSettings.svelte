<script lang="ts">
  import DeleteDialog from '../lib/DeleteDialog.svelte'
  import { isPluginId } from '../extensions/release-plugins'
  import { pluginUpdates, type CatalogPlugin, type InstalledModule } from '../extensions/module-settings'

  let { modules, catalog, catalogStatus, checking, disabled, onDisconnect, onDelete, onApply, onRefresh, onReconnect, onPackageFile }: {
    modules: readonly InstalledModule[]
    catalog: readonly CatalogPlugin[]
    catalogStatus: string
    checking: boolean
    disabled: boolean
    onApply: (plugin: CatalogPlugin) => void | Promise<void>
    onReconnect: (entry: InstalledModule) => void | Promise<void>
    onRefresh: () => void
    onPackageFile?: (source: string) => Promise<void>
    onDisconnect: (id: string) => void | Promise<void>
    onDelete: (id: string) => void | Promise<void>
  } = $props()

  let input = $state<HTMLInputElement>()!
  let packageFile = $state<{source: string; label: string}>()
  let error = $state('')
  let reading = $state(false)
  let applying = $state(false)
  let busy = $derived(disabled || applying)
  let available = $derived(catalog.filter(plugin => !modules.some(entry => entry.manifest.id === plugin.manifest.id)))
  let disconnected = $derived(modules.filter(entry => !entry.installed))
  let deleteDialog = $state<ReturnType<typeof DeleteDialog>>()
  let pendingDeletion = $state<string>()

  function requestDeletion(entry: InstalledModule) {
    if (busy) return
    pendingDeletion = entry.manifest.id
    void deleteDialog?.open('Плагин «' + entry.manifest.label + '» и его настройки будут удалены. При повторном подключении настройки начнутся с исходных.')
  }

  async function confirmDeletion() {
    if (pendingDeletion && !busy) {
      await onDelete(pendingDeletion)
      pendingDeletion = undefined
    }
  }

  function reconnect(entry: InstalledModule) {
    return runAction(() => onReconnect(entry))
  }

  let updates = $derived(pluginUpdates(modules, catalog))

  async function runAction(action: () => void | Promise<void>) {
    if (busy) return
    applying = true
    error = ''
    try { await action() }
    catch (reason) { error = reason instanceof Error ? reason.message : String(reason) }
    finally { applying = false }
  }

  async function inspect(event: Event) {
    const field = event.currentTarget as HTMLInputElement
    const file = field.files?.[0]
    field.value = ''
    if (!file || reading) return
    reading = true
    packageFile = undefined
    error = ''
    try {
      if (file.size > 3 * 1024 * 1024) throw new Error('Превышен допустимый размер файла плагина.')
      const source = await file.text()
      let header
      try { header = JSON.parse(source) } catch { throw Error('Файл не является корректным JSON.') }
      const envelope = typeof header?.catalog === 'string' && typeof header?.package === 'string'
      if ((!envelope && ![1, 2].includes(header?.apiVersion)) || !isPluginId(header?.id)) {
        throw Error('Выберите JSON-пакет из подписанного каталога.')
      }
      packageFile = { source, label: header.id }
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason)
    } finally { reading = false }
  }

  function apply(plugin: CatalogPlugin) { return runAction(() => onApply(plugin)) }
  function disconnect(id: string) { return runAction(() => onDisconnect(id)) }
</script>

<div class="settings-content">
  <section class="settings-card modules-card" aria-labelledby="plugin-catalog-title">
    <div class="module-entry">
      <h2 id="plugin-catalog-title">Каталог плагинов</h2>
      <button type="button" class="button" disabled={busy || checking}
        title="Получить свежий список, не устанавливая обновления." onclick={onRefresh}>{checking ? 'Проверяю…' : 'Проверить обновления плагинов'}</button>
    </div>
    {#if catalogStatus}<p role="status">{catalogStatus}</p>{/if}
    {#if error}<p class="status error" role="alert">{error}</p>{/if}
    {#if applying}<p role="status">Применяю изменение…</p>{/if}
    {#each available as plugin (plugin.manifest.id)}
      <div class="module-entry plugin-row">
        <div>
          <strong>{plugin.manifest.label}</strong> <small>{plugin.version}</small>
          <p>{plugin.manifest.description}</p>
        </div>
        <button type="button" class="button primary" disabled={busy} title="Подключить плагин и открыть доступ к его вкладке в настройках." onclick={() => apply(plugin)}>Подключить</button>
      </div>
    {:else}
      <p>Нет новых плагинов для подключения.</p>
    {/each}
  </section>

  <section class="settings-card modules-card" aria-labelledby="installed-plugins-title">
    <h2 id="installed-plugins-title">Подключённые плагины</h2>
    {#each modules.filter(entry => entry.installed) as entry (entry.manifest.id)}
      {@const update = updates.find(plugin => plugin.manifest.id === entry.manifest.id)}
      <div class="module-entry plugin-row">
        <div><strong>{entry.manifest.label}</strong>{#if entry.version} <small>{entry.version}</small>{/if}</div>
        <div class="module-actions">
          {#if update}
            <button type="button" class="button primary" disabled={busy} title="Установить новую версию, сохранив настройки." onclick={() => apply(update)}>Обновить до {update.version}</button>
          {/if}
          <button type="button" class="button" disabled={busy} title="Скрыть вкладку, не удаляя настройки." onclick={() => disconnect(entry.manifest.id)}>Отключить</button>
          <button type="button" class="button plugin-delete" disabled={busy} title="Удалить плагин и его настройки после подтверждения." onclick={() => requestDeletion(entry)}>Удалить полностью</button>
        </div>
      </div>
    {:else}
      <p>Нет подключённых плагинов.</p>
    {/each}
  </section>

  {#if disconnected.length}
    <section class="settings-card modules-card" aria-labelledby="disconnected-plugins-title">
      <h2 id="disconnected-plugins-title">Отключённые плагины</h2>
      {#each disconnected as entry (entry.manifest.id)}
        <div class="module-entry plugin-row">
          <div><strong>{entry.manifest.label}</strong>{#if entry.version} <small>{entry.version}</small>{/if}</div>
          <div class="module-actions">
            <button type="button" class="button" disabled={busy} title="Вернуть вкладку и сохранённые настройки плагина." onclick={() => reconnect(entry)}>Подключить снова</button>
            <button type="button" class="button plugin-delete" disabled={busy} title="Удалить плагин и его настройки после подтверждения." onclick={() => requestDeletion(entry)}>Удалить полностью</button>
          </div>
        </div>
      {/each}
    </section>
  {/if}
  <DeleteDialog bind:this={deleteDialog} heading="Удалить плагин полностью?" onDelete={confirmDeletion} />

  {#if onPackageFile}
    <details class="settings-card modules-card">
      <summary>Подключение из файла</summary>
      <input hidden type="file" accept=".json,application/json" bind:this={input} onchange={inspect} />
      <button type="button" class="button" disabled={busy || reading}
        onclick={() => input.click()}>Выбрать файл модуля</button>
      <p>Выберите package.json или JSON с пакетом и подписанным каталогом. При подключении приложение проверит подпись каталога и контрольную сумму файла.</p>
      {#if packageFile}
        <p>Выбран пакет <strong>{packageFile.label}</strong>.</p>
        <div class="module-actions">
          <button type="button" class="button primary" disabled={busy} onclick={() => runAction(async () => {
            if (packageFile && onPackageFile) await onPackageFile(packageFile.source)
            packageFile = undefined
          })}>Проверить и подключить</button>
          <button type="button" class="button" disabled={busy} onclick={() => packageFile = undefined}>Отмена</button>
        </div>
      {/if}
    </details>
  {/if}
</div>

<style>
  .modules-card + .modules-card { margin-top: 12px; }
  h2 { font-size: 15px; margin: 0; }
  p, small { color: var(--muted); font-size: 13px; overflow-wrap: anywhere; margin: 0; }
  .module-actions, .module-entry { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; justify-content: space-between; }
  .plugin-row { padding-top: 8px; border-top: 1px solid var(--border); }
  .plugin-delete:not(:disabled):is(:hover, :focus-visible) { color: var(--danger); }
  summary { cursor: pointer; font-size: 13px; }
  details[open] > .button { margin: 8px 0; }
</style>
