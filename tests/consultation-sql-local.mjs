// Exercises the exact migration trigger against a separate on-disk database.
// This is not a substitute for the installed application's restart test.
import assert from 'node:assert/strict'
import {mkdtempSync, readFileSync, realpathSync, rmSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {dirname, join} from 'node:path'
import {DatabaseSync} from 'node:sqlite'
import {test} from 'node:test'

const migration=readFileSync(new URL('../apps/src-tauri/src/consultation_intent.sql',import.meta.url),'utf8')
test('consultation recovery is atomic and never requeues a stale source',t=>{
  const root=realpathSync(tmpdir())
  const work=mkdtempSync(join(root,'simple-harness-recovery-'))
  const file=join(work,'test.sqlite')
  let db=new DatabaseSync(file)
  t.after(()=>{
    db.close()
    const resolved=realpathSync(work)
    if(resolved===work && dirname(resolved)===root) rmSync(resolved,{recursive:true,force:true})
  })
  db.exec('PRAGMA foreign_keys=ON;')
  db.exec([
    'CREATE TABLE tasks(task_id TEXT PRIMARY KEY, bot_id TEXT, chat_id TEXT, request_id TEXT, status TEXT, position INTEGER)',
    'CREATE TABLE registered_chats(bot_id TEXT, chat_id TEXT)',
    'CREATE TABLE text_progress(task_id TEXT PRIMARY KEY, result TEXT, acknowledged INTEGER, paused INTEGER)',
    'CREATE TABLE consultation_links(source_task TEXT PRIMARY KEY, advice_task TEXT UNIQUE)',
    'CREATE TABLE host_effects(task_id TEXT)',
    'CREATE TABLE catalog_checkpoints(task_id TEXT)',
  ].join(';'))
  db.exec(migration)
  db.exec("INSERT INTO registered_chats VALUES('A','chat-a'),('B','chat-b');")
  function prepare(tag,position) {
    const row=db.prepare('INSERT INTO tasks VALUES(?,?,?,?,?,?)')
    row.run('src-'+tag,'A','chat-a',tag,'failed',position)
    row.run('advice-'+tag,'B','chat-b','consult-'+tag,'running',position)
    db.prepare('INSERT INTO text_progress VALUES (?,NULL,0,0),(?,NULL,0,0)').run('src-'+tag,'advice-'+tag)
    db.prepare('INSERT INTO consultation_intents VALUES (?,?)').run('advice-'+tag,'src-'+tag)
  }
  function finish(tag) {
    db.prepare('UPDATE text_progress SET result=? WHERE task_id=?').run('{"content":"Verified advice"}','advice-'+tag)
    db.prepare("UPDATE tasks SET status='completed' WHERE task_id=?").run('advice-'+tag)
  }
  function source(tag) {
    const row=db.prepare('SELECT status,paused FROM tasks JOIN text_progress USING(task_id) WHERE task_id=?').get('src-'+tag)
    return [row.status,row.paused]
  }
  const linkCount=()=>db.prepare('SELECT count(*) AS n FROM consultation_links').get().n
  prepare('one',1)
  db.exec('BEGIN IMMEDIATE')
  finish('one')
  assert.deepEqual(source('one'),['queued',1])
  db.exec('ROLLBACK')
  assert.deepEqual(source('one'),['failed',0])
  assert.equal(linkCount(),0)
  assert.equal(db.prepare("SELECT result FROM text_progress WHERE task_id='advice-one'").get().result,null)
  db.exec('BEGIN IMMEDIATE')
  finish('one')
  db.exec('COMMIT')
  db.close()
  db=new DatabaseSync(file)
  assert.deepEqual(source('one'),['queued',1])
  assert.equal(linkCount(),1)
  assert.equal(db.prepare("SELECT result FROM text_progress WHERE task_id='advice-one'").get().result,'{"content":"Verified advice"}')
  finish('one')
  assert.equal(linkCount(),1)
  prepare('two',2)
  db.exec("INSERT INTO tasks VALUES('later','A','chat-a','newer','queued',3)")
  finish('two')
  assert.deepEqual(source('two'),['failed',0])
  assert.equal(linkCount(),1)
})
