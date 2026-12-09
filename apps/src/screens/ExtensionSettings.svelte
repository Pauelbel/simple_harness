<script lang="ts">
  import DeleteDialog from '../lib/DeleteDialog.svelte'
  import { pluginUpdates, type CatalogPlugin, type InstalledModule } from '../extensions/module-settings'

  let { modules, catalog, catalogStatus, checking, disabled, onDisconnect, onDelete, onApply, onRefresh, onReconnect }: {
    modules: readonly InstalledModule[]
    catalog: readonly CatalogPlugin[]
    catalogStatus: string
    checking: boolean
    disabled: boolean
    onApply: (plugin: CatalogPlugin) => void | Promise<void>
    onReconnect: (entry: InstalledModule) => void | Promise<void>
    onRefresh: () => void
    onDisconnect: (id: string) => void | Promise<void>
    onDelete: (id: string) => void | Promise<void>
  } = $props()

  let error = $state('')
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

</div>

<style>
  .modules-card + .modules-card { margin-top: 12px; }
  h2 { font-size: 15px; margin: 0; }
  p, small { color: var(--muted); font-size: 13px; overflow-wrap: anywhere; margin: 0; }
  .module-actions, .module-entry { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; justify-content: space-between; }
  .plugin-row { padding-top: 8px; border-top: 1px solid var(--border); }
  .plugin-delete:not(:disabled):is(:hover, :focus-visible) { color: var(--danger); }
</style>
