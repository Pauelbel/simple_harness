<script lang="ts">
  import {invoke} from '@tauri-apps/api/core'
  let {bot,chat}:{bot:string;chat:string}=$props()
  type Limits={steps:number|null;attempts:number|null;seconds:number|null}
  let steps=$state<number|undefined>(), attempts=$state<number|undefined>(), seconds=$state<number|undefined>()
  let busy=$state(false),loaded=$state(false),status=$state('')
  async function update(save:boolean){
    if(busy)return
    busy=true
    try{
      const limits=await invoke<Limits>('chat_text_limits',{binding:{botId:bot,chatId:chat},save:save?{steps:steps??null,attempts:attempts??null,seconds:seconds??null}:null})
      steps=limits.steps??undefined;attempts=limits.attempts??undefined;seconds=limits.seconds??undefined
      loaded=true;status=save?'Лимиты сохранены.':''
    }catch(e){status=String(e)}finally{busy=false}
  }
</script>
<details ontoggle={e=>{if(e.currentTarget.open&&!loaded)void update(false)}}>
  <summary>Лимиты текстовых задач</summary>
  <p>Оставьте поле пустым, чтобы отключить лимит. Шаг — один вызов текстового исполнителя. Время суммируется по завершённым вызовам и проверяется между ними.</p>
  <label>Шаги<input class="control-field" type="number" min="1" max="10000" bind:value={steps}></label>
  <label>Попытки запуска<input class="control-field" type="number" min="1" max="10000" bind:value={attempts}></label>
  <label>Время исполнения, секунд<input class="control-field" type="number" min="1" max="86400" bind:value={seconds}></label>
  <button type="button" class="button" disabled={busy||!loaded} onclick={()=>update(true)}>Сохранить лимиты</button>
  <p>Новые задачи получают эти лимиты при постановке. Для задачи на паузе измените лимит и нажмите «Продолжить задачу» в чате.</p>
  <p>После трёх вызовов подряд с тем же исходным запросом или тем же дополнением следующий повтор блокируется. Расход токенов этот исполнитель не сообщает.</p>
  {#if status}<p role="status">{status}</p>{/if}
</details>
