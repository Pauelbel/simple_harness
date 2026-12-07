<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { discover, probe, type Profile } from '../lib/model'
  import { baseUrl, modelKey } from '../lib/model-server'
  import { modelPresets } from '../../../plugins/models/provider.mjs'

  let { profile, onSave, onClose }: { profile: Profile; onSave: (value: Profile) => void; onClose?: () => void } = $props()
  let draft = $state<Profile>(untrack(() => ({ ...profile })))
  let provider = $state(untrack(() => profile.compatible ? 'compatible' :
    profile.server === modelPresets.strata ? 'strata' : 'ollama'))
  const custom = $derived(provider === 'compatible')
  let models = $state<string[]>(untrack(() => draft.model ? [draft.model] : []))
  let busy = $state('')
  let status = $state('')
  let error = $state('')
  let token = $state('')
  let stored = $state(untrack(() => !!profile.compatible?.useSaved))
  let forget = $state(false)
  const providers = [
    ['ollama', 'Ollama'], ['strata', 'Strata'], ['compatible', 'OpenAI-совместимый'],
  ] as const

  onMount(() => {
    if (custom) void lookup()
    else if (draft.model) void check('list')
  })

  function address(server: string) {
    draft = { server, model: '' }
    token = status = error = ''
    stored = forget = false
    models = []
  }

  async function lookup() {
    if (!custom || !draft.server || busy) return
    const before = draft.server
    try {
      const exists = await modelKey('exists', baseUrl(before, true))
      if (custom && draft.server === before) stored = exists
    } catch { /* Saving or checking the address reports validation errors. */ }
  }

  function connection(): Profile {
    const server = baseUrl(draft.server, custom)
    return { server, model: draft.model.trim(),
      ...(custom ? { compatible: { useSaved: stored && !forget && !token.trim() } } : {}) }
  }

  async function check(action: 'list' | 'probe' | 'save') {
    if (busy) return
    busy = action
    error = status = ''
    try {
      const next = connection()
      const key = token.trim()
      if (action === 'list') {
        models = await discover(next, key)
        if (!next.model || (!custom && !models.includes(next.model))) draft.model = models[0] ?? ''
        if (!models.length) status = custom ? 'Введите имя модели вручную.' : 'На сервере пока нет моделей.'
      } else if (action === 'probe') {
        status = 'Модель ответила: ' + await probe(next, key)
      } else {
        if (!next.model) throw Error('Укажите модель.')
        if (next.compatible && (key || forget)) {
          stored = await modelKey(key ? 'save' : 'remove', next.server, key || undefined)
          next.compatible.useSaved = stored
          token = ''
          forget = false
        }
        onSave(next)
        status = 'Модель выбрана'
        onClose?.()
      }
    } catch (reason) { error = reason instanceof Error ? reason.message : String(reason) }
    finally { busy = '' }
  }
</script>

<form class="editor models" onsubmit={event => { event.preventDefault(); void check('save') }}>
  <h2>Модель</h2>
  <div class="presets">
    {#each providers as [id, name]}
      <button class="button" type="button" aria-pressed={provider === id} disabled={!!busy}
        onclick={() => {
          if (id === provider) return
          provider = id
          address(id === 'compatible' ? '' : modelPresets[id])
        }}>{name}</button>
    {/each}
  </div>
  <div class="field">
    <label>Адрес сервера<input type="url" required disabled={!!busy} value={draft.server}
      placeholder={custom ? 'https://example.com/v1' : modelPresets.ollama}
      oninput={e => address(e.currentTarget.value)} onblur={lookup}/></label>
    <button type="button" class="button" disabled={!!busy || !draft.server.trim()} onclick={() => check('list')}>
      {busy === 'list' ? 'Поиск…' : 'Найти модели'}
    </button>
  </div>
  {#if custom}
    <div class:field={stored}>
      <label>Ключ API<input type="password" autocomplete="off" spellcheck="false" maxlength="2560"
        placeholder={stored && !forget ? 'Ключ сохранён в Windows' : 'Если требуется'} disabled={!!busy}
        bind:value={token} oninput={() => { forget = false; error = status = '' }}/></label>
      {#if stored}
        <button class="button" type="button" disabled={!!busy} onclick={() => { forget = !forget; token = '' }}>
          {forget ? 'Отменить удаление' : 'Удалить ключ'}
        </button>
      {/if}
    </div>
    <div class="field">
      <label>Имя модели<input required list="available-models" maxlength="200" placeholder="Введите или выберите"
        disabled={!!busy} bind:value={draft.model} oninput={() => error = status = ''}/></label>
      <datalist id="available-models">{#each models as name}<option value={name}></option>{/each}</datalist>
      {@render testButton()}
    </div>
    <p class="hint">Сервер получит сообщения, вложения и данные памяти. Ключ хранится в диспетчере учётных данных Windows.</p>
  {:else if models.length}
    <div class="field">
      <label>Модель<select bind:value={draft.model} disabled={!!busy} onchange={() => status = error = ''}>
        {#each models as name}<option value={name}>{name}</option>{/each}
      </select></label>
      {@render testButton()}
    </div>
  {/if}
  {#if error}<p role="alert">{error}</p>{:else if status}<p role="status">{status}</p>{/if}
  <footer>
    {#if onClose}<button type="button" class="button quiet" onclick={onClose}>Отмена</button>{/if}
    <button type="submit" class="button primary" disabled={!draft.model.trim() || !!busy}>{onClose ? 'Готово' : 'Сохранить'}</button>
  </footer>
</form>

{#snippet testButton()}
  <button type="button" class="button" disabled={!!busy || !draft.model.trim()} onclick={() => check('probe')}>
    {busy === 'probe' ? 'Проверяю…' : 'Проверить ответ'}
  </button>
{/snippet}

<style>
  form.models { max-width: 600px; margin-inline: auto; gap: 12px; }
  .presets { display: flex; flex-wrap: wrap; gap: 5px; }
  .presets button[aria-pressed="true"] { background: var(--selected); color: var(--accent); font-weight: 600; }
  .field { display: grid; align-items: end; grid-template-columns: minmax(0, 1fr) 138px; gap: 10px; }
  .field button { min-height: 38px; justify-content: center; }
  p { font-size: 13px; margin: 0; overflow-wrap: anywhere; }
</style>
