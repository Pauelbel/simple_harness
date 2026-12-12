use crate::models::{request_with_messages, server::Server, ChatMessage, ModelAction};
use crate::task_store::{ChatBinding, Snapshot, TaskStore};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

type Error = Box<dyn std::error::Error + Send + Sync>;
const DAY: i64 = 86400;
fn now() -> Result<i64, Error> {
    Ok(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs() as i64)
}
fn latest(now: i64, minute: i64) -> i64 {
    (now - minute * 60).div_euclid(DAY) * DAY + minute * 60
}

#[derive(Serialize)]
pub struct Schedule {
    minute: i64,
    text: String,
    next: i64,
    revision: String,
    server: String,
    model: String,
}
#[derive(Deserialize)]
#[serde(tag="action",rename_all="lowercase",deny_unknown_fields)]
pub enum Action {
    Read,
    Save {minute:i64,text:String,server:String,model:String},
    Disable {revision:String},
    Skip {revision:String, occurrence:i64},
    Confirm {revision:String, occurrence:i64},
}
fn read(db:&rusqlite::Connection,b:&ChatBinding)->Result<Option<Schedule>,Error> {
    Ok(db.query_row("SELECT minute,message,next,revision,server,model FROM text_schedules WHERE bot=? AND chat=?",params![b.bot_id,b.chat_id],|r|Ok(Schedule{minute:r.get(0)?,text:r.get(1)?,next:r.get(2)?,revision:r.get(3)?,server:r.get(4)?,model:r.get(5)?})).optional()?)
}

#[tauri::command]
pub async fn chat_schedule(app:AppHandle,binding:ChatBinding,operation:Action)->Result<Option<Schedule>,String>{
    tauri::async_runtime::spawn_blocking(move || change(&app,&binding,operation,now()?))
        .await.map_err(|_|"Расписание недоступно.")?.map_err(|e:Error|e.to_string())
}
fn change(app:&AppHandle,b:&ChatBinding,op:Action,time:i64)->Result<Option<Schedule>,Error>{
    let store=app.state::<TaskStore>();
    let mut db=store.open()?;
    let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let folder:String=tx.query_row("SELECT primary_folder FROM registered_bots JOIN registered_chats USING(bot_id) WHERE bot_id=? AND chat_id=?",params![b.bot_id,b.chat_id],|r|r.get(0))?;
    match op {
        Action::Read=>return read(&tx,b),
        Action::Save{minute,text,server,model}=>{
            let server=Server::local(&server)?;
            if !(0..1440).contains(&minute)||text.trim().is_empty()||text.len()>2048||model.trim().is_empty()||model.len()>200{return Err("Проверьте время, модель и текст (до 2048 байт).".into())}
            tx.execute("INSERT INTO text_schedules(bot,chat,minute,message,server,model,next) VALUES(?,?,?,?,?,?,?) ON CONFLICT(bot) DO UPDATE SET chat=excluded.chat,minute=excluded.minute,message=excluded.message,server=excluded.server,model=excluded.model,next=excluded.next,revision=lower(hex(randomblob(16)))",params![b.bot_id,b.chat_id,minute,text,server.endpoint(),model,latest(time,minute)+DAY])?;
        }
        Action::Disable{revision}=>{
            if tx.execute("DELETE FROM text_schedules WHERE bot=? AND chat=? AND revision=?",params![b.bot_id,b.chat_id,revision])?!=1{return Err("Расписание уже изменилось.".into())}
        }
        Action::Skip{revision,occurrence}=>{
            if tx.execute("UPDATE text_schedules SET next=?+86400 WHERE bot=? AND chat=? AND revision=? AND next<=? AND minute*60=?%86400 AND ? BETWEEN ? AND ?+86399",params![occurrence,b.bot_id,b.chat_id,revision,occurrence,occurrence,time,occurrence,occurrence])?!=1{return Err("Предложение устарело.".into())}
        }
        Action::Confirm{revision,occurrence}=>{
            let s=read(&tx,b)?.ok_or("Расписание отключено.")?;
            if s.revision!=revision || s.next>occurrence || latest(time,s.minute)!=occurrence{return Err("Предложение устарело.".into())}
            let server=Server::local(&s.server)?;
            let profile=serde_json::to_string(&(server.endpoint(),&s.model))?;
            let snapshot=Snapshot{model_id:profile,credential_target:None,system_prompt:String::new(),primary_folder:Some(folder.into()),grants:vec![],ask_permission:true,context_window:8192,output_limit:4096};
            let mut messages=vec![ChatMessage{role:"user".into(),content:s.text}];
            let request=format!("schedule-{}-{}",revision,occurrence);
            let id:String=tx.query_row("INSERT INTO tasks(bot_id,chat_id,request_id,message,snapshot) VALUES(?,?,?,?,?) RETURNING task_id",params![b.bot_id,b.chat_id,request,serde_json::to_string(&messages)?,serde_json::to_string(&snapshot)?],|r|r.get(0))?;
            tx.execute("INSERT INTO text_progress(task_id) VALUES(?)",[&id])?;
            tx.execute("UPDATE text_schedules SET next=? WHERE bot=?",params![occurrence+DAY,b.bot_id])?;
            tx.commit()?;
            store.dispatch_text(db,b,id,||false,|updates|{
                messages.extend(updates.iter().map(|s|ChatMessage{role:"user".into(),content:s.clone()}));
                tauri::async_runtime::block_on(request_with_messages(ModelAction::Reply,&server,Some(&s.model),Some(&messages),&[],None))
            })?;
            return read(&store.open()?,b)
        }
    }
    tx.commit()?;
    read(&db,b)
}

// Only occurrences crossed by this running process are eligible for automatic dispatch.
// A long sleep, restart or an older missed occurrence leaves one offer for the owner.
pub fn start(app:AppHandle) {
    std::thread::spawn(move || {
        let mut previous=now().unwrap_or(i64::MAX);
        loop {
            std::thread::sleep(std::time::Duration::from_secs(15));
            let Ok(current)=now() else {continue};
            if current>=previous && current-previous<=60 {
                let handles=due(&app,previous,current).unwrap_or_default();
                for (binding,revision,occurrence) in handles {
                    let handle=app.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        let _=change(&handle,&binding,Action::Confirm{revision,occurrence},current);
                    });
                }
            }
            previous=current;
        }
    });
}
fn due(app:&AppHandle,previous:i64,current:i64)->Result<Vec<(ChatBinding,String,i64)>,Error>{
    let path=app.path().app_data_dir()?.join("bot-tasks.sqlite3");
    if !path.is_file(){return Ok(vec![])}
    let db=rusqlite::Connection::open_with_flags(path,rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut stmt=db.prepare("SELECT bot,chat,revision,next FROM text_schedules WHERE next>? AND next<=?")?;
    let rows=stmt.query_map(params![previous,current],|r|Ok((ChatBinding{bot_id:r.get(0)?,chat_id:r.get(1)?},r.get(2)?,r.get(3)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}
