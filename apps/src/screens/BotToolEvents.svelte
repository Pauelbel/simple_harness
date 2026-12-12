<script lang="ts">
  import { invoke,isTauri } from '@tauri-apps/api/core'
  import { listen } from '@tauri-apps/api/event'
  import { onMount, tick } from 'svelte'
  type Approval={token:string;bot:string;operation:string;path:string;change:string}
  type Result={runId:string;operation:string;status:string;callId?:string;token?:string}
  let {title,record}:{title:(id:string)=>string; record:(event:Result)=>void}=$props()
  let queue=$state<Approval[]>([])
  let error=$state('')
  let deciding=$state(false)
  let dialog:HTMLDialogElement
  const active=$derived(queue[0])
  function hide(token:string){
    queue=queue.filter(a=>a.token!==token)
    if(!queue.length && dialog?.open) dialog.close()
  }
  async function decide(approved:boolean){
    if(!active || deciding)return
    const token=active.token
    deciding=true
    try {
      const accepted=await invoke<boolean>('chat_decide_file_approval',{token,approved})
      hide(token)
      error=accepted?'':'Запрос подтверждения истёк.'
    }
    catch(e){error=String(e)}finally{deciding=false}
  }
  onMount(()=>{
    if(!isTauri())return
    const events=[
      listen<Approval>('bot-file-approval', ({payload})=>{
        if(queue.some(item=>item.token===payload.token))return
        error=''
        queue=[...queue,payload]
        void tick().then(()=>{if(queue.length&&!dialog.open)dialog.showModal()})
      }),
      listen<string>('bot-file-approval-ended',({payload})=>hide(payload)),
      listen<Result>('bot-file-result',({payload})=>record(payload))
    ]
    return()=>{for(const pending of events)void pending.then(unlisten=>unlisten()).catch(()=>{})}
  })
</script>

<dialog bind:this={dialog} aria-label="Подтверждение действия бота" oncancel={e=>{e.preventDefault();void decide(false)}}>
  {#if active}
    <h2>Разрешить действие бота?</h2>
    <p>{title(active.bot)} · {active.operation}</p>
    <p class="file-path">{active.path}</p>
    <pre>{active.change}</pre>
    {#if error}<p role="alert">{error}</p>{/if}
    <footer><button disabled={deciding} type="button" class="button" onclick={()=>decide(false)}>Отказать</button>
      <button disabled={deciding} type="button" class="button primary" onclick={()=>decide(true)}>Разрешить один раз</button></footer>
  {/if}
</dialog>
<style>
  dialog pre { white-space:pre-wrap; overflow:auto; max-width:min(620px,75vw); max-height:40vh; }
  .file-path { overflow-wrap:anywhere; max-width:min(620px,75vw); }
</style>
