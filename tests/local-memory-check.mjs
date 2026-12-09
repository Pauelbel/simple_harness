// Runs the same synthetic regression dialogue as the app against an installed Ollama model.
import {checkMemoryModel} from '../apps/src/lib/memory-model-check.ts'
import {memoryTemperature} from '../apps/src/lib/bot-memory-extraction.ts'

const model=process.argv[2]
if (!model) throw Error('Pass the name of an installed local Ollama model.')
await checkMemoryModel(async messages=>{
  const response=await fetch('http://127.0.0.1:11434/v1/chat/completions',{
    method:'POST',headers:{'Content-Type':'application/json'},
    body:JSON.stringify({model,messages,temperature:memoryTemperature,max_tokens:3072,stream:false}),signal:AbortSignal.timeout(90000),
  })
  if (!response.ok) throw Error('Local model returned HTTP '+response.status)
  const content=(await response.json()).choices[0].message.content
  if (process.argv.includes('--trace')) console.log(content)
  return content
},27648)
console.log('Template recall, correction, one-off task and multi-turn assembly checks passed.')
