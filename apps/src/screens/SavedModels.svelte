<script lang="ts">
  import Icon from '../lib/WorkspaceIcon.svelte'
  import { probe, type Profile } from '../lib/model'
  import { modelId, statusLabels, type ModelLibrary } from '../lib/model-library.svelte'

  let { library, choose, remove, disabled }: {
    library: ModelLibrary
    choose: (profile: Profile) => void
    remove?: (profile: Profile) => void
    disabled: boolean
  } = $props()

  async function test(profile: Profile) {
    try { await library.track(profile, () => probe(profile)) }
    catch { /* The row reports the failed check. */ }
  }
</script>

{#if library.saved.length}
  <section aria-label="Сохранённые модели">
    <h3>Сохранённые модели</h3>
    <div class="saved-list">
      {#each library.saved as item, index (modelId(item))}
        {@const selected = modelId(item) === modelId(library.selected)}
        {@const state = library.status(item)}
        {@const name = item.model + ' · ' + item.server}
        <div class="saved-row" class:selected>
          <button type="button" class="choose" {disabled} aria-pressed={selected}
            aria-label={'Выбрать ' + name} aria-describedby={"saved-status-" + index} title={name + ' · ' + statusLabels[state]} onclick={() => choose(item)}>
            <i class="model-dot" data-state={state} aria-hidden="true"></i>
            <span class="identity"><span>{item.model}</span><small>{item.server.replace(/^https?:\/\//, '')}</small></span>
            <span class="state" id={"saved-status-" + index} aria-live="polite" data-state={state}>{statusLabels[state]}</span>
          </button>
          <button type="button" class="button quiet" disabled={disabled || state === 'pending'}
            aria-label={'Проверить ' + name} title="Отправить короткий запрос модели" onclick={() => test(item)}>Проверить</button>
          {#if remove}
            <button class="button quiet remove" type="button" {disabled} aria-label={'Убрать ' + name}
              title="Убрать из списка. Ключ сервера останется в Windows" onclick={() => remove?.(item)}>
              <Icon name="trash" size={15}/>
            </button>
          {/if}
        </div>
      {/each}
    </div>
  </section>
{/if}

<style>
  section { min-width: 0; }
  h3 { margin: 0 0 6px; color: var(--muted); font-size: 12px; font-weight: 500; }
  .saved-list { max-height: 126px; overflow-y: auto; scrollbar-width: thin; }
  .saved-row { display: flex; align-items: center; border-radius: 7px; min-height: 42px; padding-right: 4px; }
  .saved-row:hover { background: var(--hover); }
  .saved-row.selected { background: var(--selected); }
  .choose { flex: 1; display: flex; min-width: 0; align-items: center; text-align: left; gap: 10px;
    border: 0; background: none; font-size: 13px; padding: 3px 10px; cursor: pointer; border-radius: 7px; }
  .identity { flex: 1; display: grid; min-width: 0; gap: 1px; }
  .identity > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .selected .identity span { font-weight: 600; }
  small, .state { color: var(--muted); font-size: 12px; }
  .state[data-state="online"] { color: var(--success); }
  .state[data-state="offline"], .remove:hover { color: var(--danger); }
  .saved-row .button { padding-inline: 8px; font-size: 12px; }
</style>
