<script lang="ts">
  import Icon from '../lib/Icon.svelte'
  import { zoomLevels, type InterfaceZoom } from '../lib/interface-zoom.svelte'
  import { interfaceFonts } from '../lib/interface-fonts'
  import { defaultSystemPrompt, promptLimit, type SystemPrompt } from '../lib/system-prompt.svelte'

  import type { createExtensions } from '../extensions/manager.svelte'
  import ExtensionSwitches from './ExtensionSwitches.svelte'
  let { dark, font, zoom, disabled, onToggleTheme, onFont, extensions, systemPrompt }: {
    extensions?: ReturnType<typeof createExtensions>
    systemPrompt?: SystemPrompt
    dark: boolean
    font: string
    zoom: InterfaceZoom
    disabled: boolean
    onToggleTheme: () => void
    onFont: (font: string) => void
  } = $props()
</script>

<div class="settings-content">
  <section class="settings-card" aria-labelledby="appearance-title">
    <h2 id="appearance-title">Оформление</h2>
    <button type="button" role="switch" aria-checked={dark} class="folder-setting theme-setting" {disabled} onclick={onToggleTheme}>
      <Icon name={dark ? 'moon' : 'sun'} size={18} />
      <strong>Тёмная тема</strong>
      <span class="switch-track" class:enabled={dark} aria-hidden="true"></span>
    </button>
    <label class="font-setting">
      <span><strong>Масштаб интерфейса</strong><small>Ctrl+− уменьшает, Ctrl++ увеличивает, Ctrl+0 сбрасывает</small></span>
      <select aria-label="Масштаб интерфейса" value={zoom.percent} {disabled} onchange={e => zoom.set(Number(e.currentTarget.value))}>
        {#each zoomLevels as level}<option value={level}>{level} %</option>{/each}
      </select>
    </label>
    <label class="font-setting">
      <strong>Шрифт интерфейса</strong>
      <select value={font} {disabled} onchange={(event) => onFont(event.currentTarget.value)}>
        {#each interfaceFonts as option (option.id)}
          <option value={option.id}>{option.label}</option>
        {/each}
      </select>
    </label>
    <p class="font-preview">Съешь ещё этих мягких французских булок, да выпей чаю. 0123456789</p>
  </section>
  {#if systemPrompt}
    {@const prompt = systemPrompt}
    <section class="settings-card prompt" aria-labelledby="prompt-title">
      <h2 id="prompt-title"><label for="system-prompt">Системный промпт</label></h2>
      <span class="workspace-help" id="prompt-help">Действует со следующего сообщения во всех чатах. Память и навыки добавляются отдельно.</span>
      <textarea id="system-prompt" class="control-field" rows="5" aria-describedby="prompt-help"
        placeholder="Например, отвечай кратко и приводи примеры." disabled={disabled || prompt.readOnly}
        aria-invalid={prompt.tooLong} bind:value={prompt.draft} oninput={() => prompt.error = ''}></textarea>
      {#if prompt.error}
        <span role="alert" class="danger">{prompt.error}</span>
      {:else if prompt.tooLong}
        <span role="alert" class="danger">Сократите промпт до {promptLimit} символов.</span>
      {/if}
      <footer>
        <span class="workspace-help" role="status">
          {#if !prompt.draft.trim()}Пустое поле вернёт исходный текст.
          {:else if prompt.dirty}Не сохранено
          {:else if !prompt.error}Сохранено{/if}
        </span>
        <button class="button" disabled={disabled || prompt.readOnly || prompt.draft === defaultSystemPrompt}
          onclick={() => { prompt.draft = defaultSystemPrompt; prompt.error = '' }}>По умолчанию</button>
        <button class="button primary" disabled={disabled || prompt.readOnly || !prompt.dirty || prompt.tooLong}
          onclick={() => prompt.save()}>Сохранить</button>
      </footer>
    </section>
  {/if}
  {#if extensions}<ExtensionSwitches {extensions}/>{/if}
</div>

<style>
  h2 { font-size: 17px; margin: 0 0 4px; }
  .switch-track { width: 32px; height: 18px; border: 1px solid var(--border); border-radius: 10px; padding: 2px; }
  .switch-track::before { content: ''; display: block; width: 12px; height: 12px; border-radius: 50%; background: var(--muted); }
  .switch-track.enabled::before { margin-left: auto; background: var(--accent); }
  .font-setting { display: flex; align-items: center; justify-content: space-between; gap: 12px; font-size: 13px; }
  select { min-width: 128px; height: var(--compact-control-height); font: inherit; color: var(--text); background: var(--surface-2); border: 1px solid var(--field-border); border-radius: var(--control-radius); }
  .font-setting small { display: block; margin-top: 3px; font-size: 12px; color: var(--muted); }
  .font-preview { color: var(--muted); font-size: 13px; margin: 0; overflow-wrap: anywhere; }
  .prompt { margin-top: 16px; font-size: 13px; }
  .prompt h2 { margin: 0; }
  .prompt textarea { width: 100%; resize: vertical; line-height: 1.5; padding: 8px 10px; }
  .prompt footer { display: flex; align-items: center; justify-content: flex-end; flex-wrap: wrap; gap: 8px; }
  .prompt footer span { margin-right: auto; }
  @media (max-height: 680px) {
    .prompt textarea { height: 6em; }
  }
  select:focus-visible { outline: 1px solid var(--accent); }
</style>
