<script lang="ts">
  import {invoke} from '@tauri-apps/api/core'
  import type {Profile} from '../lib/model-server'
  let {bot,chat,profile,system,memorySearch}:{system:string;memorySearch?:object;bot:string;chat:string;profile?:Profile}=$props()
  type Schedule={selected_version:string|null;context_saved:boolean;minute:number;text:string;revision:string;next:number;server:string;model:string}
  let choices=$state<{id:string;name:string}[]>([]), selected=$state('')
  async function open(){
    await act({action:'read'})
    try{choices=await invoke('chat_task_skill_choices',{binding:{botId:bot,chatId:chat}})}catch(e){error=String(e)}
  }
  let schedule=$state<Schedule|null>(null), time=$state('09:00'), text=$state(''), error=$state(''), busy=$state(false)
  let current=$state(Math.floor(Date.now()/1000))
  const occurrence=$derived(schedule ? Math.floor((current-schedule.minute*60)/86400)*86400+schedule.minute*60 : 0)
  async function act(operation:Record<string,unknown>){
    if(busy)return
    busy=true
    try{
      schedule=await invoke<Schedule|null>('chat_schedule',{binding:{botId:bot,chatId:chat},operation})
      current=Math.floor(Date.now()/1000)
      if(schedule){
        selected=schedule.selected_version ?? ''
        time=new Date(schedule.minute*60000).toISOString().slice(11,16)
        text=schedule.text
      }
      error=''
    }catch(e){error=String(e)}finally{busy=false}
  }
  function save(){
    if(!profile || profile.compatible){error='Выберите сохранённую локальную модель.';return}
    const [h,m]=time.split(':').map(Number)
    void act({action:'save',context:{system,memorySearch,selectedVersion:selected||null},minute:h*60+m,text,server:profile.server,model:profile.model})
  }
</script>
<details ontoggle={e=>{if(e.currentTarget.open) void open()}}>
  <summary>Расписание текстовой задачи</summary>
  <label>Ежедневно по UTC<input class="control-field" type="time" bind:value={time}/></label>
  <label>Задача<textarea class="control-field" bind:value={text} maxlength="2048"></textarea></label>
  <label>Навык для сохранения расписания<select class="control-field" bind:value={selected}><option value="">Без навыка</option>{#each choices as choice}<option value={choice.id}>{choice.name}</option>{/each}</select></label>
  <button type="button" class="button" onclick={save} disabled={busy || !time || !text.trim()}>Сохранить расписание</button>
  {#if schedule}
    {#if !schedule.context_saved}<p>Сохраните расписание заново, чтобы привязать настройки бота и возобновить запуск.</p>{/if}
    <p>Модель {schedule.model} · Ближайшее время {new Date(schedule.next*1000).toISOString().slice(0,16).replace('T',' ')} UTC</p>
    <button type="button" class="button" disabled={busy} onclick={()=>act({action:'disable',revision:schedule?.revision})}>Отключить расписание</button>
    {#if occurrence>=schedule.next}
      <p>Есть пропущенная задача. Добавить один актуальный запуск в очередь?</p>
      {#each [['confirm','Добавить в очередь'],['skip','Пропустить']] as option}
        <button type="button" class="button" disabled={busy} onclick={()=>act({action:option[0],revision:schedule?.revision,occurrence})}>{option[1]}</button>
      {/each}
    {/if}
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</details>
