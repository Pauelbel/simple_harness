import { invoke, isTauri } from '@tauri-apps/api/core'

export type Batch = {
  rows: [boolean,number,number,number][]; fixed:number; envelopeBytes:number
  envelopeChars:number; maximum:number; target:number
}

export async function planBatch(batch:Batch):Promise<number> {
  if (isTauri()) return invoke<number>('chat_plan_compaction',{batch})
  const response = await fetch('/__msa-dev/context', {
    method:'POST',headers:{'content-type':'application/json','x-msa-dev':'context'},
    body:JSON.stringify(batch),
  })
  if (!response.ok) throw Error('Не удалось запустить планирование контекста в Python.')
  return response.json()
}
