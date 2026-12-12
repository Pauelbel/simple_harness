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

test('PDF extension and renamed PDF header stop before passage selection',async()=>{
  const streams=['(irrelevant) Tj','(late quartz) Tj']
  const objects=[
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >>',
    ...[5,6].map(id=>'<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Resources << /Font << /F1 7 0 R >> >> /Contents '+id+' 0 R >>'),
    ...streams.map(s=>{
      const content='BT /F1 10 Tf '+s+' ET'
      return '<< /Length '+content.length+' >>\nstream\n'+content+'\nendstream'
    }),
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>'
  ]
  let pdf='%PDF-1.4\n'
  const offsets=[]
  for(const obj of objects){
    offsets.push(pdf.length)
    pdf+=offsets.length+' 0 obj\n'+obj+'\nendobj\n'
  }
  pdf+='%'+'.'.repeat(40000)+'\n'
  const xref=pdf.length
  pdf+='xref\n0 8\n0000000000 65535 f \n'+offsets.map(n=>String(n).padStart(10,'0')+' 00000 n \n').join('')
  pdf+='trailer\n<< /Size 8 /Root 1 0 R >>\nstartxref\n'+xref+'\n%%EOF'
  for(const [name,expected] of [['source.PDF',[]],['source.md',[[0,32768]]]]){
    const file=new File([pdf],name)
    const reads=[]
    const slice=file.slice.bind(file)
    file.slice=(start,end)=>{reads.push([start,end]);return slice(start,end)}
    await assert.rejects(selectExcerpts(file,'quartz'),/Чтение PDF пока недоступно/)
    assert.deepEqual(reads,expected)
  }
})

test('Russian question selects the late inflected noun and excludes question wording alone',async()=>{
  const question='Как долго хранятся черновики?'
  const noise='Как долго идут сборки?'
  const quote='Срок хранения черновика — 14 дней'
  for(const name of ['памятка.txt','памятка.md']){
    const file=new File([noise+'\n'+'другая строка\n'.repeat(9000)+quote],name)
    assert.deepEqual(await selectExcerpts(file,question),{source:name,passages:[{line:9002,column:1,text:quote}]})
    await assert.rejects(selectExcerpts(new File([noise],name),question),/Укажите название предмета или ключевое слово/)
  }
})
