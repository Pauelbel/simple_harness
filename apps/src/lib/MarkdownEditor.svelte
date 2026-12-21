<script lang="ts">
  import { onMount } from 'svelte'
  import { on } from 'svelte/events'
  import { languages } from '@codemirror/language-data'
  import { CrepeBuilder } from '@milkdown/crepe/builder'
  import { blockEdit } from '@milkdown/crepe/feature/block-edit'
  import { codeMirror } from '@milkdown/crepe/feature/code-mirror'
  import { cursor } from '@milkdown/crepe/feature/cursor'
  import { imageBlock } from '@milkdown/crepe/feature/image-block'
  import { linkTooltip } from '@milkdown/crepe/feature/link-tooltip'
  import { listItem } from '@milkdown/crepe/feature/list-item'
  import { placeholder } from '@milkdown/crepe/feature/placeholder'
  import { table } from '@milkdown/crepe/feature/table'
  import { toolbar } from '@milkdown/crepe/feature/toolbar'
  import { topBar } from '@milkdown/crepe/feature/top-bar'
  import { editorViewCtx, editorViewOptionsCtx, parserCtx, serializerCtx } from '@milkdown/kit/core'
  import { Plugin, PluginKey, TextSelection } from '@milkdown/kit/prose/state'
  import { CellSelection, isInTable, selectedRect } from '@milkdown/kit/prose/tables'
  import { Decoration, DecorationSet, type EditorView } from '@milkdown/kit/prose/view'
  import { $prose as prosePlugin } from '@milkdown/kit/utils'
  import './markdown-editor.css'
  import { codeHighlight } from './code-highlight'
  import { labelEditorControls, labelTopBarIcon } from './editor-labels'
  import {
    copyableTable, insertTableColumns, parseTableClipboard, pasteTable, pasteTableBelow,
    readTableClipboard, removeTableColumns, selectTableColumn, tableClipboardHtml, tableSelection, writeTableClipboard, type TableSelection,
  } from './note-tables'

  const removableBlocks = new Set([
    'blockquote', 'code_block', 'bullet_list', 'ordered_list', 'table', 'image-block', 'hr',
  ])

  const blockToRemove = new PluginKey<{ from: number; to: number } | null>('noteBlockToRemove')
  const noteDecorations = prosePlugin(() => new Plugin({
    key: blockToRemove,
    state: {
      init: () => null,
      apply: (transaction) => transaction.getMeta(blockToRemove) ?? null,
    },
    props: {
      decorations(state) {
        const block = blockToRemove.getState(state)
        const first = state.doc.firstChild
        const decorations: Decoration[] = []
        if (block) decorations.push(Decoration.node(block.from, block.to, { class: 'note-block-to-remove' }))
        // Floating editor controls can precede the heading in the DOM.
        if (first?.type.name === 'heading') {
          decorations.push(Decoration.node(0, first.nodeSize, { class: 'note-first-heading' }))
        }
        return DecorationSet.create(state.doc, decorations)
      },
    },
  }))

  function clearPendingRemoval(view: EditorView) {
    if (blockToRemove.getState(view.state)) {
      view.dispatch(view.state.tr.setMeta(blockToRemove, null))
    }
  }

  function selectPreviousBlock(view: EditorView, event: KeyboardEvent): boolean {
    const { state } = view
    const pending = blockToRemove.getState(state)
    if (event.key !== 'Backspace' || event.isComposing || event.ctrlKey
      || event.metaKey || event.altKey || event.shiftKey) {
      clearPendingRemoval(view)
      return false
    }
    if (!(event.target instanceof Element) || event.target.closest('[contenteditable]') !== view.dom) return false
    const cursor = state.selection instanceof TextSelection ? state.selection.$cursor : null
    if (!cursor || cursor.depth !== 1 || cursor.parentOffset !== 0
      || cursor.parent.type.name !== 'paragraph') return false
    const before = state.doc.resolve(cursor.before())
    const block = before.nodeBefore
    if (!block || !removableBlocks.has(block.type.name)) return false

    // Keep focus in the paragraph. CodeMirror takes focus on a ProseMirror node selection.
    if (event.repeat) return true
    const from = before.pos - block.nodeSize
    const to = before.pos
    const transaction = pending?.from === from && pending.to === to
      ? state.tr.delete(from, to)
      : state.tr.setMeta(blockToRemove, { from, to })
    view.dispatch(transaction.scrollIntoView())
    return true
  }

  let {
    value,
    fontSize,
    onChange,
    onZoom,
  }: {
    value: string
    fontSize: number
    onChange: (markdown: string) => void
    onZoom: (increase: boolean) => void
  } = $props()

  let shell: HTMLDivElement
  let root: HTMLDivElement
  let editor: CrepeBuilder | undefined
  let initialMarkdown: string
  let initialSerialization: string
  let notice = $state('')
  let failed = $state(false)
  let noticeTimer: ReturnType<typeof setTimeout> | undefined
  let selectedColumns = $state<TableSelection>()
  let columnCount = $state<number | undefined>(1)
  let clipboardBusy = $state(false)
  const columnCountValid = $derived(Number.isInteger(columnCount) && columnCount! >= 1 && columnCount! <= 100)

  const showTableControls = prosePlugin(() => new Plugin({
    view(view) {
      selectedColumns = tableSelection(view)
      return {
        update(view, previous) {
          if (previous.doc !== view.state.doc || !previous.selection.eq(view.state.selection)) {
            selectedColumns = tableSelection(view)
          }
        },
      }
    },
  }))

  function withView(action: (view: EditorView) => void) {
    editor?.editor.action(ctx => action(ctx.get(editorViewCtx)))
  }

  export function focus() {
    // ProseMirror restores its own selection when the browser selection moved to another screen.
    withView(view => view.focus())
  }

  async function copyTable(selected: boolean) {
    if (!editor || clipboardBusy) return
    clipboardBusy = true
    try {
      const data = editor.editor.action((ctx) => {
        const view = ctx.get(editorViewCtx)
        const table = copyableTable(view, selected)
        if (!table) return
        const markdown = ctx.get(serializerCtx)(view.state.schema.topNodeType.create(null, table))
        return { table, markdown }
      })
      if (!data) return
      await writeTableClipboard(data.table, data.markdown)
      if (editor) showNotice(selected ? 'Столбцы скопированы' : 'Таблица скопирована')
    } catch { if (editor) showNotice('Не удалось скопировать таблицу') }
    finally { clipboardBusy = false }
  }

  async function insertFromClipboard() {
    if (!editor || clipboardBusy) return
    const data = editor.editor.action((ctx) => {
      const view = ctx.get(editorViewCtx)
      if (!isInTable(view.state)) return
      const { table, tableStart } = selectedRect(view.state)
      return { view, table, at: tableStart - 1, parser: ctx.get(parserCtx) }
    })
    if (!data) return
    clipboardBusy = true
    try {
      const clipboard = await readTableClipboard()
      if (data.view.isDestroyed) return
      const table = parseTableClipboard(data.view.state.schema, clipboard, data.parser, true)
      if (!table) { showNotice('В буфере обмена нет таблицы'); return }
      if (pasteTableBelow(data.view, data.at, data.table, table.node)) showNotice('Таблица вставлена ниже')
      else showNotice('Таблица изменилась. Выберите место и повторите вставку.')
    } catch { if (!data.view.isDestroyed) showNotice('Буфер обмена недоступен. Вставьте таблицу через Ctrl+V.') }
    finally { clipboardBusy = false }
  }

  export function readMarkdown(): string | undefined {
    if (!editor) return undefined
    const serialized = editor.getMarkdown()
    return serialized === initialSerialization ? initialMarkdown : serialized
  }

  function showNotice(message: string) {
    notice = message
    clearTimeout(noticeTimer)
    noticeTimer = setTimeout(() => { notice = '' }, 1800)
  }

  function keepScrollPosition() {
    let width = root.clientWidth
    let anchor: { range: Range; offset: number } | undefined

    function readingPosition() {
      const content = root.querySelector('.ProseMirror')
      if (!content) return
      const bounds = content.getBoundingClientRect()
      const viewport = shell.getBoundingClientRect()
      const toolbar = root.querySelector('.milkdown-top-bar')?.getBoundingClientRect()
      const top = Math.max(viewport.top, toolbar?.bottom ?? viewport.top)
      const left = bounds.left + parseFloat(getComputedStyle(content).paddingLeft)
      return { content, top, left }
    }

    function remember() {
      if (root.clientWidth !== width || shell.scrollTop === 0) {
        if (shell.scrollTop === 0) anchor = undefined
        return
      }
      const position = readingPosition()
      const range = position && document.caretRangeFromPoint(position.left + 2, position.top + 2)
      anchor = range && position.content.contains(range.startContainer) && range.getClientRects().length
        ? { range, offset: range.getBoundingClientRect().top - position.top }
        : undefined
    }

    const stopScrollListener = on(shell, 'scroll', remember, { passive: true })
    const observer = new ResizeObserver(() => {
      const nextWidth = root.clientWidth
      if (!nextWidth || width === nextWidth) return
      width = nextWidth
      const position = readingPosition()
      if (anchor && position?.content.contains(anchor.range.startContainer) && anchor.range.getClientRects().length) {
        const shift = anchor.range.getBoundingClientRect().top - position.top - anchor.offset
        if (Math.abs(shift) >= 1) shell.scrollTop += shift
      }
      remember()
    })
    observer.observe(root, { box: 'border-box' })
    return () => {
      stopScrollListener()
      observer.disconnect()
    }
  }

  onMount(() => {
    const stopKeepingScrollPosition = keepScrollPosition()
    const stopWheelListener = on(shell, 'wheel', (event) => {
      if (!event.ctrlKey || event.altKey || event.metaKey || event.deltaY === 0) return
      event.preventDefault()
      onZoom(event.deltaY < 0)
    }, { passive: false, capture: true })
    let disposed = false
    initialMarkdown = value
    const stopLabeling = labelEditorControls(root)
    const crepe = new CrepeBuilder({ root, defaultValue: initialMarkdown })
      .addFeature(cursor)
      .addFeature(listItem)
      .addFeature(linkTooltip, {
        inputPlaceholder: 'Адрес ссылки',
        onCopyLink: () => { if (!disposed) showNotice('Ссылка скопирована') },
      })
      .addFeature(imageBlock, {
        inlineUploadButton: 'Выбрать файл',
        inlineUploadPlaceholderText: 'или вставить ссылку',
        blockUploadButton: 'Выбрать файл',
        blockUploadPlaceholderText: 'или вставить ссылку',
        blockConfirmButton: 'Вставить',
        blockCaptionPlaceholderText: 'Подпись к изображению',
      })
      .addFeature(blockEdit, { blockHandle: { getOffset: () => 4 } })
      .addFeature(placeholder, { text: 'Начните писать…', mode: 'block' })
      .addFeature(toolbar, {
        boldLabel: 'Полужирный',
        italicLabel: 'Курсив',
        strikethroughLabel: 'Зачёркнутый',
        codeLabel: 'Код в строке',
        linkLabel: 'Ссылка',
      })
      .addFeature(codeMirror, {
        languages,
        theme: codeHighlight,
        copyText: 'Копировать',
        onCopy: () => { if (!disposed) showNotice('Код скопирован') },
        searchPlaceholder: 'Поиск языка',
        noResultText: 'Язык не найден',
      })
      .addFeature(table)
      .addFeature(topBar, {
        buildTopBar: (builder) => {
          for (const group of builder.build()) {
            for (const item of group.items) item.icon = labelTopBarIcon(item.key, item.icon)
          }
        },
        headingOptions: [
          { label: 'Текст', level: null },
          ...([1, 2, 3, 4, 5, 6] as const).map((level) => ({
            label: `Заголовок ${level}`, level,
          })),
        ],
      })
    crepe.editor.use(noteDecorations).use(showTableControls).config((ctx) => {
      ctx.update(editorViewOptionsCtx, (options) => ({
        ...options,
        handleKeyDown: (view, event) => selectPreviousBlock(view, event)
          || options.handleKeyDown?.(view, event) || false,
        handlePaste(view, event, slice) {
          const clipboard = event.clipboardData
          if (clipboard && !(event.target instanceof Element && event.target.closest('.cm-editor'))) {
            try {
              const table = parseTableClipboard(view.state.schema, {
                html: clipboard.getData('text/html'), text: clipboard.getData('text/plain'),
              }, ctx.get(parserCtx))
              if (table && pasteTable(view, event, table)) return true
            } catch { /* Let the editor process clipboard input it could not import as a table. */ }
          }
          return options.handlePaste?.(view, event, slice) ?? false
        },
        handleDOMEvents: {
          ...options.handleDOMEvents,
          copy(view, event) {
            const selection = view.state.selection
            if (event.clipboardData && selection instanceof CellSelection && selection.isColSelection()) {
              const table = copyableTable(view, true)
              if (table) {
                const markdown = ctx.get(serializerCtx)(view.state.schema.topNodeType.create(null, table))
                event.clipboardData.setData('text/html', tableClipboardHtml(table))
                event.clipboardData.setData('text/plain', markdown)
                event.preventDefault()
                return true
              }
            }
            return options.handleDOMEvents?.copy?.(view, event) ?? false
          },
          pointerdown(view, event) {
            clearPendingRemoval(view)
            return options.handleDOMEvents?.pointerdown?.(view, event) ?? false
          },
          blur(view, event) {
            clearPendingRemoval(view)
            return options.handleDOMEvents?.blur?.(view, event) ?? false
          },
        },
      }))
    })
    crepe.on((listener) => {
      listener.markdownUpdated((_ctx, markdown, previous) => {
        if (editor && markdown !== previous) {
          onChange(markdown === initialSerialization ? initialMarkdown : markdown)
        }
      })
    })
    const creation = crepe.create().then(() => {
      if (disposed) return
      initialSerialization = crepe.getMarkdown()
      editor = crepe
    }).catch(() => {
      if (!disposed) failed = true
    })
    return () => {
      stopWheelListener()
      stopKeepingScrollPosition()
      stopLabeling()
      disposed = true
      editor = undefined
      clearTimeout(noticeTimer)
      void creation.then(() => crepe.destroy())
    }
  })
</script>

<div class="editor-frame">
  <div class="editor-shell" bind:this={shell} style:--note-font-size={`${fontSize}px`}>
    <div class="editor-mount" bind:this={root}></div>
  </div>
  {#if failed}<div class="editor-feedback" role="alert">Не удалось открыть редактор заметки.</div>{/if}
  <div class="editor-feedback" class:visible={notice} role="status">{notice}</div>
  {#if selectedColumns}
    <section class="table-tools" aria-label="Действия с таблицей">
      <div class="column-picker" role="group" aria-label="Столбцы. Shift и нажатие выбирают диапазон">
        <span>Столбцы</span>
        {#each Array.from({length: selectedColumns.width}, (_, index) => index) as index (index)}
          <button type="button" class="button" class:primary={index >= selectedColumns.from && index <= selectedColumns.to}
            aria-pressed={index >= selectedColumns.from && index <= selectedColumns.to}
            title="Удерживайте Shift для выбора диапазона" aria-label={`Столбец ${index + 1}`}
            onclick={(event) => withView(view => {
              selectTableColumn(view, index, event.shiftKey)
              if (event.detail) view.focus()
            })}>{index + 1}</button>
        {/each}
      </div>
      <div class="table-actions">
        <label>Добавить <input type="number" min="1" max="100" step="1" aria-label="Количество новых столбцов" bind:value={columnCount} /></label>
        <button type="button" class="button" disabled={!columnCountValid} onclick={() => withView(view => insertTableColumns(view, 'left', columnCount!))}>Слева</button>
        <button type="button" class="button" disabled={!columnCountValid} onclick={() => withView(view => insertTableColumns(view, 'right', columnCount!))}>Справа</button>
        <button type="button" class="button" disabled={selectedColumns.to - selectedColumns.from + 1 === selectedColumns.width}
          title={selectedColumns.to - selectedColumns.from + 1 === selectedColumns.width ? 'Оставьте хотя бы один столбец' : undefined}
          onclick={() => withView(removeTableColumns)}>Удалить выбранные</button>
        <button type="button" class="button" disabled={clipboardBusy} onclick={() => copyTable(false)}>Копировать таблицу</button>
        <button type="button" class="button" disabled={clipboardBusy} onclick={() => copyTable(true)}>Копировать столбцы</button>
        <button type="button" class="button" disabled={clipboardBusy} onclick={insertFromClipboard}>Вставить таблицу ниже</button>
      </div>
    </section>
  {/if}
</div>

<style>
  .editor-frame {
    --table-controls-space: 112px;
    position: relative; isolation: isolate; height: 100%; min-width: 0; min-height: 0;
    display: flex; flex-direction: column;
  }
  .editor-shell { flex: 1 1 0; scrollbar-gutter: stable; }
  .editor-frame:has(:global(.milkdown-table-block)) .editor-shell {
    --editor-bottom-gutter: calc(36px + var(--table-controls-space));
    scroll-padding-bottom: var(--table-controls-space);
  }
  .editor-frame:has(.table-tools) .editor-feedback.visible { bottom: calc(min(var(--table-controls-space), 42%) + 8px); }
  .table-tools {
    position: absolute; z-index: 20; inset: auto 0 0;
    display: grid; grid-template-rows: auto minmax(0, 1fr);
    max-height: min(var(--table-controls-space), 42%);
    gap: 5px; padding: 6px 8px; border-top: 1px solid var(--border);
    background: var(--surface-2); font-size: 12px;
  }
  .column-picker, .table-actions { display: flex; align-items: center; gap: 5px; }
  .column-picker { overflow-x: auto; padding-bottom: 2px; }
  .column-picker > * { flex: none; }
  .column-picker button { min-width: 26px; justify-content: center; }
  .table-actions { flex-wrap: wrap; align-content: start; overflow: auto; }
  .table-actions label { display: flex; align-items: center; gap: 4px; }
  .table-actions input { width: 3.75rem; min-height: 24px; padding: 2px 4px; color: inherit; background: var(--raised); border: 1px solid var(--field-border); border-radius: 4px; }
</style>
