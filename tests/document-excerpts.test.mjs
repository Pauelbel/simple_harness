import assert from 'node:assert/strict'
import {test} from 'node:test'
import {selectExcerpts} from '../apps/src/lib/document-excerpts.ts'

test('bounded UTF-8 reads retain ranked passages, source coordinates and original bytes',async()=>{
  const source='x'.repeat(32767)+'я\n'+'irrelevant\n'.repeat(5000)+'alpha only\nalpha beta: chosen\nnot for the model'
  const bytes=new TextEncoder().encode(source)
  const file=new File([bytes],'guide.md')
  const reads=[]
  const slice=file.slice.bind(file)
  file.slice=(a,b)=>{reads.push(b-a);return slice(a,b)}
  file.arrayBuffer=()=>{throw Error('whole file read')}
  const doc=await selectExcerpts(file,'alpha beta')
  assert.equal(doc.source,'guide.md')
  assert.deepEqual(doc.passages.map(p=>[p.line,p.column,p.text]),[[5003,1,'alpha beta: chosen'],[5002,1,'alpha only']])
  assert.ok(reads.length>1 && Math.max(...reads)<=32768)
  assert.deepEqual(new Uint8Array(await slice().arrayBuffer()),bytes)
})
test('unsupported files, binary bytes, unmatched questions and whole-document matches are rejected',async()=>{
  for(const file of [new File(['alpha'],'x.pdf'),new File(['alpha'],'x.txt'),new File(['alpha\x00'],'x.md'),new File([new Uint8Array([0xff])],'x.txt'),new File(['other text'],'x.txt')])
    await assert.rejects(selectExcerpts(file,'alpha'))
})
