<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  type OpenRequest={bot:string;chat:string;position:number;request:number;attempt:number;decided:boolean}
  let {bot,chat,openChat}: {bot:string;chat:string;openChat?:(bot:string,chat:string)=>boolean} = $props()
  const checkpoints = new Map([
    ['text_limit:steps','лимит шагов'], ['text_limit:attempts','лимит попыток'],
    ['text_limit:time','лимит времени'], ['text_limit:tokens','ограничение бюджета токенов'],
    ['text_limit:loop','обнаружен повтор'], ['text_limit:time_unknown','исход вызова неизвестен после ограничения времени']
  ])
  type Activity = {last_limit_checkpoint:string|null;position:number; status:string; approvals:number; denials:number; pending:number;input_tokens:number|null;output_tokens:number|null}
  type Detail={position:number;attempts:number|null;queued_at:number|null;started_at:number|null;finished_at:number|null;saved_results:number}
  let details=$state<Record<number,Detail>>({})
  let requests=$state<OpenRequest[]>([])
  const readRequests=()=>invoke<OpenRequest[]>('chat_open_save_requests',{binding:{botId:bot,chatId:chat}})
  async function go(item:OpenRequest){
    try{
      requests=(await readRequests()).filter(r=>r.bot===bot)
      if(!requests.some(r=>r.chat===item.chat && r.position===item.position && r.request===item.request && r.attempt===item.attempt && r.decided===item.decided)){
        error='Запрос уже закрыт или изменился.'
      }else if(!openChat?.(bot,item.chat)){error='Чат запроса недоступен.'}
    }catch{error='Не удалось проверить запрос.'}
  }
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
      const [activity,runs,open]=await Promise.all([
        invoke<Activity[]>('chat_task_activity',{bot}),
        invoke<Detail[]>('chat_task_run_details',{binding:{botId:bot,chatId:chat}}),
        readRequests(),
      ])
      requests=open.filter(r=>r.bot===bot)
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
  let pageAddress=$state(''), pageGoal=$state(''), pageSnapshot=$state<string|null>(null)
  let pagePending=$state(false), pageDeclined=$state(false)
  async function snapshotPage(event:SubmitEvent){
    event.preventDefault()
    if(pagePending) return
    pageSnapshot=null; pageDeclined=false; error=''
    pagePending=true
    try {
      const address=new URL(pageAddress.trim()).href
      const goal=pageGoal.trim()
      const png=await invoke<string|null>('chat_read_page_snapshot',{binding:{botId:bot,chatId:chat},address,goal})
      if(png===null) pageDeclined=true
      else pageSnapshot='data:image/png;base64,'+png
    }catch(e){error=String(e)}
    finally{pagePending=false}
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
  <details>
    <summary>Снимок HTTPS-страницы</summary>
    <p>Для активной задачи этого чата. Читает только открытый текст UTF-8 после подтверждения. Без входа на сайт и переходов.</p>
    <form onsubmit={snapshotPage}>
      <label>HTTPS-адрес <input type="url" bind:value={pageAddress} maxlength="2048" required></label>
      <label>Зачем открыть <input bind:value={pageGoal} maxlength="320" required></label>
      <button class="button" type="submit" disabled={pagePending}>Запросить снимок</button>
    </form>
    {#if pagePending}<p role="status">Ожидаем снимок…</p>{/if}
    {#if pageDeclined}<p role="status">Чтение отменено.</p>{/if}
    {#if pageSnapshot}<img src={pageSnapshot} alt="Офлайн-снимок страницы" style="max-width:100%">{/if}
  </details>
  {#if exported}<p role="status">Отчёт записан.</p>{/if}
  {#if report!==null}<p role="status">На странице отчёта задач: {report}</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if copied}<p role="status">Отчёт скопирован.</p>{/if}
  {#if loading}<p role="status">Загрузка…</p>
  {:else if loaded}
    {#each requests as item (item.request)}
      <p>Сохранение результата задачи № {item.position} · Запрос № {item.request} · Попытка {item.attempt} · {item.decided ? 'Решение сохранено, ожидает обработки' : 'Ожидает решения'}
        <button class="button" type="button" onclick={()=>go(item)}>Открыть чат запроса № {item.request}</button></p>
    {/each}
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
