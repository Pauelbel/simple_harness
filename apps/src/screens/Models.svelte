<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { discover, probe, type Profile } from '../lib/model'
  import { baseUrl, modelKey } from '../lib/model-server'
  import { modelPresets } from '../../../plugins/models/provider.mjs'
  import { modelId, type ModelLibrary } from '../lib/model-library.svelte'
  import SavedModels from './SavedModels.svelte'

  let { library, onClose }: { library: ModelLibrary; onClose?: () => void } = $props()
  const profile = $derived(library.selected)
  let draft = $state<Profile>(untrack(() => ({ ...profile })))
  function preset(item: Profile) {
    return item.compatible ? 'compatible' : item.server === modelPresets.strata ? 'strata' : 'ollama'
  }
  let provider = $state(untrack(() => preset(profile)))
  const custom = $derived(provider === 'compatible')
  let models = $state<string[]>(untrack(() => draft.model ? [draft.model] : []))
  let busy = $state('')
  let status = $state('')
  let error = $state('')
  let token = $state('')
  let stored = $state(untrack(() => !!profile.compatible?.useSaved))
  let forget = $state(false)
  let testedAt = 0
  const providers = [
    ['ollama', 'Ollama'], ['strata', 'Strata'], ['compatible', 'OpenAI-совместимый'],
  ] as const

  onMount(refresh)

  function refresh() {
    if (custom) void lookup()
    else if (draft.model) {
      const current = draft
      void discover(current).then(names => {
        if (draft === current && !busy) models = [...new Set([draft.model, ...names])]
      }).catch(() => { /* Manual discovery shows errors. Saved choices remain available offline. */ })
    }
  }

  function choose(item: Profile) {
    try {
      library.save(item)
      if (onClose) return onClose()
      provider = preset(item)
      address(item.server)
      draft.model = item.model
      models = [item.model]
      stored = !!item.compatible?.useSaved
      refresh()
    } catch (reason) { error = String(reason) }
  }

  function remove(item: Profile) {
    try {
      const current = modelId(item) === modelId(profile)
      library.remove(item)
      if (current) {
        provider = preset(profile)
        address(profile.server)
      }
      status = 'Модель убрана из списка'
    } catch (reason) { error = String(reason) }
  }

  function address(server: string) {
    draft = { server, model: '' }
    token = status = error = ''
    testedAt = 0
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
        if (!next.model) draft.model = models[0] ?? ''
        else if (!custom && !models.includes(next.model)) models.unshift(next.model)
        if (!models.length) status = custom ? 'Введите имя модели вручную.' : 'На сервере пока нет моделей.'
      } else if (action === 'probe') {
        testedAt = 0
        const request = () => probe(next, key)
        const answer = key || forget ? await request() : await library.track(next, request)
        if (key || forget) testedAt = Date.now()
        status = 'Модель ответила: ' + answer
      } else {
        if (!next.model) throw Error('Укажите модель.')
        const keyChanged = !!next.compatible && !!(key || forget)
        if (next.compatible && keyChanged) {
          stored = await modelKey(key ? 'save' : 'remove', next.server, key || undefined)
          next.compatible.useSaved = stored
          token = ''
          forget = false
        }
        library.save(next, keyChanged, testedAt)
        testedAt = 0
        status = 'Модель сохранена'
        onClose?.()
      }
    } catch (reason) { error = reason instanceof Error ? reason.message : String(reason) }
    finally { busy = '' }
  }
</script>

<form class="editor models" onsubmit={event => { event.preventDefault(); void check('save') }}>
  <h2>Модель</h2>
  {#if onClose}<SavedModels {library} {choose} disabled={!!busy}/>{/if}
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
        bind:value={token} oninput={() => { forget = false; testedAt = 0; error = status = '' }}/></label>
      {#if stored}
        <button class="button" type="button" disabled={!!busy} onclick={() => { forget = !forget; testedAt = 0; token = status = error = '' }}>
          {forget ? 'Отменить удаление' : 'Удалить ключ'}
        </button>
      {/if}
    </div>
    <div class="field">
      <label>Имя модели<input required list="available-models" maxlength="200" placeholder="Введите или выберите"
        disabled={!!busy} bind:value={draft.model} oninput={() => { testedAt = 0; error = status = '' }}/></label>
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
  {#if !onClose}<SavedModels {library} {choose} {remove} disabled={!!busy}/>{/if}
</form>

{#snippet testButton()}
  <button type="button" class="button" disabled={!!busy || !draft.model.trim()} onclick={() => check('probe')}>
    {busy === 'probe' ? 'Проверяю…' : 'Проверить ответ'}
  </button>
{/snippet}

<style>
  form.models { grid-template-columns: minmax(0, 1fr); max-width: 600px; margin-inline: auto; gap: 9px; }
  form.models label { gap: 4px; }
  form.models :is(input, select), form.models .field button { min-height: 32px; padding-block: 5px; }
  form.models footer { margin: 0; }
  form.models .hint { font-size: 12px; line-height: 1.4; }
  .presets { display: flex; flex-wrap: wrap; gap: 5px; }
  .presets button[aria-pressed="true"] { background: var(--selected); color: var(--accent); font-weight: 600; }
  .field { display: grid; align-items: end; grid-template-columns: minmax(0, 1fr) 138px; gap: 10px; }
  .field button { justify-content: center; }
  p { font-size: 13px; margin: 0; overflow-wrap: anywhere; }
</style>
