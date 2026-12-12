<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  let {bot,chat}: {bot:string;chat:string} = $props()
  const checkpoints = new Map([
    ['text_limit:steps','лимит шагов'], ['text_limit:attempts','лимит попыток'],
    ['text_limit:time','лимит времени'], ['text_limit:tokens','ограничение бюджета токенов'],
    ['text_limit:loop','обнаружен повтор'], ['text_limit:time_unknown','исход вызова неизвестен после ограничения времени']
  ])
  type Activity = {last_limit_checkpoint:string|null;position:number; status:string; approvals:number; denials:number; pending:number;input_tokens:number|null;output_tokens:number|null}
  type Detail={position:number;attempts:number|null;queued_at:number|null;started_at:number|null;finished_at:number|null;saved_results:number}
  let details=$state<Record<number,Detail>>({})
  const localTime=(seconds:number)=>new Date(seconds*1000).toLocaleString()
  const states: Record<string,string> = {queued:'В очереди', running:'В работе', waiting_permission:'Ожидает решения', approved:'Одобрена', completed:'Завершена', failed:'Ошибка', cancelled:'Отменена'}
  let rows = $state<Activity[]>([])
  let loading = $state(false), loaded = $state(false), error = $state(''), copied = $state(false)
  async function refresh() {
    if (loading) return
    loading = true
    copied = false
    error = ''
    try {
      const [activity,runs]=await Promise.all([
        invoke<Activity[]>('chat_task_activity',{bot}),
        invoke<Detail[]>('chat_task_run_details',{binding:{botId:bot,chatId:chat}}),
      ])
      rows=activity
      details=Object.fromEntries(runs.map(run=>[run.position,run]))
      loaded=true
    }
    catch { loaded = false; error = 'Не удалось загрузить журнал.' }
    finally { loading = false }
  }
  let report=$state<number|null>(null)
  async function browse(){
    try {report=await invoke<number|null>('chat_read_queue_report',{binding:{botId:bot,chatId:chat}})}
    catch(e){error=String(e)}
  }
  let exported=$state(false)
  async function exportReport(){
    try{exported=await invoke<boolean>('chat_export_activity',{binding:{botId:bot,chatId:chat}})}
    catch(e){error=String(e)}
  }
  async function copy() {
    try { await navigator.clipboard.writeText(JSON.stringify({version:2, tasks:rows}, null, 2)); copied = true }
    catch { error = 'Буфер обмена недоступен.' }
  }
</script>

<details ontoggle={(event) => {if (event.currentTarget.open) void refresh()}}>
  <summary>Задачи и разрешения</summary>
  <p class="hint">Последние 100 задач этого бота. Отчёт содержит номера, состояния и количество решений.</p>
  <button class="button" type="button" onclick={refresh} disabled={loading}>Обновить</button>
  <button class="button" type="button" onclick={copy} disabled={!loaded || loading}>Копировать JSON</button>
  <button class="button" type="button" onclick={browse}>Прочитать отчёт очереди в браузере</button>
  <button class="button" type="button" onclick={exportReport}>Экспортировать отчёт JSON</button>
  {#if exported}<p role="status">Отчёт записан.</p>{/if}
  {#if report!==null}<p role="status">На странице отчёта задач: {report}</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if copied}<p role="status">Отчёт скопирован.</p>{/if}
  {#if loading}<p role="status">Загрузка…</p>
  {:else if loaded}
    {#each rows as row (row.position)}
      <p>№ {row.position} · {states[row.status]} · Ожидают решения {row.pending} · Одобрено {row.approvals} · Отклонено {row.denials}</p>
      {#if details[row.position]}
        {@const run=details[row.position]}
        <details><summary>Подробности задачи № {row.position}</summary>
          {#if row.last_limit_checkpoint && checkpoints.has(row.last_limit_checkpoint)}
            <p>Последняя контрольная точка ограничения — {checkpoints.get(row.last_limit_checkpoint)}.</p>
          {/if}
          <p>Токены по данным модели · Вход: {row.input_tokens ?? 'неизвестно'} · Выход: {row.output_tokens ?? 'неизвестно'}</p>
          <p>Попыток: {run.attempts ?? 0} · Файлов результата сохранено: {run.saved_results}</p>
          {#if run.queued_at}<p>Поставлена в очередь: {localTime(run.queued_at)}</p>{/if}
          {#if run.started_at}<p>Первый запуск: {localTime(run.started_at)}</p>{/if}
          {#if run.finished_at}<p>Завершена: {localTime(run.finished_at)}</p>{/if}
        </details>
      {/if}
    {:else}<p>Задач пока нет.</p>{/each}
  {/if}
</details>
