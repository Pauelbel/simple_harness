// The renderer cache can lag behind a committed edit when WebView is killed.
type Revision = {id:string; description:string; promptVersions:string[]}
type PromptOwner = {id:string; registeredChatId?:string; description:string; promptVersions?:string[]}
function database():Promise<IDBDatabase>{
  return new Promise((resolve,reject)=>{
    const request=indexedDB.open('simple-harness.prompt-revisions',1)
    request.onupgradeneeded=()=>request.result.createObjectStore('bots',{keyPath:'id'})
    request.onsuccess=()=>resolve(request.result)
    request.onerror=()=>reject(request.error)
  })
}
export async function loadRevisions():Promise<Map<string,Revision>>{
  const db=await database()
  try{
    const rows=await new Promise<Revision[]>((resolve,reject)=>{
      const request=db.transaction('bots').objectStore('bots').getAll()
      request.onsuccess=()=>resolve(request.result)
      request.onerror=()=>reject(request.error)
    })
    return new Map(rows.map(row=>[row.id,row]))
  }finally{db.close()}
}
export async function commitRevision(owner:PromptOwner,description:string):Promise<void>{
  const db=await database()
  try{
    await new Promise<void>((resolve,reject)=>{
      const tx=db.transaction('bots','readwrite',{durability:'strict'})
      const store=tx.objectStore('bots')
      const prior=store.get(owner.id)
      prior.onsuccess=()=>{
        const row:Revision|undefined=prior.result
        if(row && row.description!==owner.description){tx.abort();return}
        store.put({id:owner.id,description,promptVersions:[...(row?.promptVersions??owner.promptVersions??[]),owner.description]})
      }
      tx.oncomplete=()=>resolve()
      tx.onabort=()=>reject(Error('Инструкция изменилась или запись не удалась. Откройте настройки заново.'))
    })
  }finally{db.close()}
}

export function reconcileRevisions(owners:PromptOwner[],revisions:Map<string,Revision>){
  let changed=false
  for(const owner of owners){
    const row=owner.registeredChatId && revisions.get(owner.id)
    if(row && (row.description!==owner.description || JSON.stringify(row.promptVersions)!==JSON.stringify(owner.promptVersions))){
      owner.description=row.description
      owner.promptVersions=[...row.promptVersions]
      changed=true
    }
  }
  return changed
}

export let promptRecoveryFailed=false
export function markPromptRecoveryFailed(){promptRecoveryFailed=true}
