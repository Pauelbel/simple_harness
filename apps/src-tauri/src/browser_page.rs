// Owner-initiated read of a single approved public text document.
// Edge only renders a local snapshot; it never navigates to the requested URL.
use crate::task_store::ChatBinding;
use reqwest::Url;
use rusqlite::{params, Connection};
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

#[tauri::command]
pub async fn chat_read_page_snapshot(
    app: AppHandle,
    binding: ChatBinding,
    address: String,
    goal: String,
) -> Result<Option<String>, String> {
    use base64::Engine as _;
    tauri::async_runtime::spawn_blocking(move || {
        let store = app.state::<crate::task_store::TaskStore>();
        let db = store.open().map_err(|_| "Очередь недоступна.")?;
        let (task, run): (String, i64) = db.query_row(
            "SELECT t.task_id, r.id FROM tasks t JOIN task_runs r ON r.task_id=t.task_id
             WHERE t.bot_id=?1 AND t.chat_id=?2 AND t.status='running' AND r.status='running'
             ORDER BY r.attempt DESC LIMIT 1",
            params![binding.bot_id, binding.chat_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).map_err(|_| "На этом чате нет активной задачи для чтения страницы.")?;
        let result=tauri::async_runtime::block_on(read_reviewed_page(
            &app, &db, &binding, &task, run, &goal, &address,
            |review| app.dialog().message(format!(
                "Разрешить один запрос GET?\n\nАдрес: {}\nЦель: {}\n\nТолько текст, без входа на сайт и переходов.",
                review.address, review.goal,
            )).title("Снимок страницы").buttons(MessageDialogButtons::OkCancel).blocking_show(),
            |host| (host, 443).to_socket_addrs().map_err(|_| "Не удалось разрешить адрес.")
                .map(|peers| peers.filter_map(|peer| match peer.ip() { IpAddr::V4(ip)=>Some(ip), _=>None }).collect())
                .map_err(str::to_owned),
        ))?;
        Ok(result.map(|png| base64::engine::general_purpose::STANDARD.encode(png)))
    }).await.map_err(|_| "Чтение страницы прервано.".to_owned())?
}


#[derive(Debug)]
struct PageReview<'a> {
    binding: &'a ChatBinding,
    task: &'a str,
    run: i64,
    goal: &'a str,
    address: Url,
    profile: String,
}

// Conservative IPv4-only subset. The eventual transport must connect to this
// exact peer with TLS for the approved hostname and no proxy or second lookup.
fn public_peer(ip: Ipv4Addr) -> bool {
    let [a,b,c,_]=ip.octets();
    !matches!(a,0|10|127|224..=255)
        && !(a==100 && (64..=127).contains(&b))
        && !(a==169 && b==254)
        && !(a==172 && (16..=31).contains(&b))
        && !(a==192 && (b==0 || b==168 || (b==88 && c==99)))
        && !(a==198 && (b==18 || b==19 || (b==51 && c==100)))
        && !(a==203 && b==0 && c==113)

}

fn review_page<'a>(
    db: &Connection, binding: &'a ChatBinding, task: &'a str, run: i64,
    goal: &'a str, raw: &str, confirm: impl FnOnce(&PageReview) -> bool,
    resolve: impl FnOnce(&str) -> Result<Vec<Ipv4Addr>, String>,
) -> Result<(PageReview<'a>, Ipv4Addr), String> {
    let active=|| db.query_row(include_str!("current_host_attempt.sql"),
        params![binding.bot_id,binding.chat_id,task,run],|r|r.get::<_,bool>(0))
        .map_err(|_| "Очередь недоступна.".to_owned());
    if !active()? || !crate::validation::label_ok(goal,320) || raw.len()>2048 {
        return Err("Недопустимая задача или цель.".into());
    }
    let url=Url::parse(raw).map_err(|_|"Недопустимый адрес.")?;
    let host=url.domain().ok_or("Требуется доменное имя.")?;
    if url.scheme()!="https" || url.as_str()!=raw || url.port().is_some()
        || !url.username().is_empty() || url.password().is_some() || url.fragment().is_some()
        || !host.contains('.') || host.ends_with('.') || host.split('.').any(|label|
            label.is_empty() || label.starts_with('-') || label.ends_with('-') ||
            !label.bytes().all(|b| b.is_ascii_alphanumeric() || b==b'-'))
        || ["localhost","local","internal","lan","home","corp","arpa","onion"].contains(&host.rsplit('.').next().unwrap_or(""))
    {return Err("Нужен точный публичный HTTPS-адрес.".into());}
    let bot=uuid::Uuid::parse_str(&binding.bot_id).map_err(|_|"Неизвестный профиль.")?;
    let request=PageReview{binding,task,run,goal,address:url,profile:format!("browser-page-{bot}")};
    if !confirm(&request) || !active()? {return Err("Чтение не разрешено.".into());}
    let peers=resolve(request.address.domain().ok_or("Нет домена.")?)?;
    if peers.is_empty() || !peers.iter().copied().all(public_peer) || !active()? {
        return Err("Адрес назначения не разрешён.".into());
    }
    Ok((request,peers[0]))
}

// Redirects and subresources never
// receive a grant. Each invocation opens a fresh client without cookie storage.
async fn read_reviewed_page(
    app:&tauri::AppHandle, db: &Connection, binding: &ChatBinding, task: &str, run: i64, goal: &str,
    raw: &str, confirm: impl FnOnce(&PageReview) -> bool,
    resolve: impl FnOnce(&str) -> Result<Vec<Ipv4Addr>,String>,
) -> Result<Option<Vec<u8>>,String> {
    use std::io::{Read,Write};
    use std::process::Stdio;
    let mut denied = false;
    let candidate = review_page(db,binding,task,run,goal,raw,|review| {
        let approved = confirm(review);
        denied = !approved;
        approved
    },resolve);
    if denied { return Ok(None); }
    let (review,peer) = candidate?;
    let active=|| db.query_row(include_str!("current_host_attempt.sql"),
        params![binding.bot_id,binding.chat_id,task,run],|r|r.get::<_,bool>(0))
        .map_err(|_|"Очередь недоступна.".to_owned());
    let address=std::net::SocketAddr::from((peer,443));
    let host=review.address.domain().ok_or("Нет домена.")?;
    let client=crate::transport::http_builder(5).no_proxy().https_only(true)
        .resolve(host,address).build().map_err(|_|"Не удалось открыть клиент.")?;
    if !active()? {return Err("Попытка задачи устарела.".into());}
    let response=client.get(review.address).send().await.map_err(|_|"Страница недоступна.")?;
    if response.remote_addr()!=Some(address) || response.status()!=reqwest::StatusCode::OK ||
        response.headers().contains_key(reqwest::header::CONTENT_ENCODING) ||
        response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v|v.to_str().ok())
            .and_then(|v|v.split(';').next())!=Some("text/plain") {
        return Err("Ответ страницы отклонён.".into());
    }
    let text=String::from_utf8(crate::transport::read_response(response,4096,"Страница").await?)
        .map_err(|_|"Страница должна содержать текст UTF-8.")?;
    if text.is_empty() || text.contains('\0') {return Err("Нет отображаемого текста.".into());}
    if !active()? {return Err("Попытка задачи устарела.".into());}
    let runtime=app.path().resource_dir().map_err(|_|"Компонент недоступен.")?.join("browser-report");
    let profile=app.path().app_local_data_dir().map_err(|_|"Профиль недоступен.")?.join(review.profile);
    let mut child=super::offline_helper(&runtime,&profile).arg("--snapshot")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
        .map_err(|_|"Не удалось открыть снимок.")?;
    if child.stdin.take().ok_or("Нет канала снимка.")?.write_all(text.as_bytes()).is_err() {
        let _=child.kill(); let _=child.wait(); return Err("Не удалось передать снимок.".into());
    }
    let stdout=child.stdout.take().ok_or("Нет канала изображения.")?;
    const CAP:usize=4*1024*1024;
    let reader=std::thread::spawn(move || {
        let mut png=Vec::new();
        stdout.take((CAP+1) as u64).read_to_end(&mut png).map(|_|png)
    });
    let deadline=std::time::Instant::now()+std::time::Duration::from_secs(40);
    let success=loop {
        match child.try_wait() {
            Ok(Some(status))=>break status.success(),
            Ok(None) if std::time::Instant::now()<deadline=>std::thread::sleep(std::time::Duration::from_millis(50)),
            _=>{let _=child.kill();let _=child.wait();break false;}
        }
    };
    let png=reader.join().ok().and_then(Result::ok).ok_or("Нет изображения.")?;
    if !success || png.len()>CAP || !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("Снимок не подтверждён.".into());
    }
    if !active()? {return Err("Попытка задачи устарела.".into());}
    Ok(Some(png))
}

#[test]
fn reviewed_attempt_precedes_resolution_and_rejects_mixed_destinations() {
    let db=Connection::open_in_memory().unwrap();
    let bot="a1000000-0000-4000-8000-000000000001";
    let binding=ChatBinding{bot_id:bot.into(),chat_id:"chat".into()};
    db.execute_batch("CREATE TABLE registered_chats(bot_id,chat_id);
        CREATE TABLE tasks(task_id,bot_id,chat_id,status);
        CREATE TABLE task_runs(id,task_id,attempt,status);").unwrap();
    db.execute("INSERT INTO registered_chats VALUES(?,'chat')",[bot]).unwrap();
    db.execute("INSERT INTO tasks VALUES('task',?,'chat','running')",[bot]).unwrap();
    db.execute("INSERT INTO task_runs VALUES(3,'task',1,'running')",[]).unwrap();
    let url="https://site.example/report";
    let public=Ipv4Addr::new(93,184,216,34);
    let approved=review_page(&db,&binding,"task",3,"Прочитать отчёт",url,|r| {
        r.address.as_str()==url && r.goal=="Прочитать отчёт" && r.profile==format!("browser-page-{bot}")
    }, |_|Ok(vec![public])).unwrap();
    assert_eq!(approved.1,public);
    for address in ["file:///report","https://127.0.0.1/report","https://service.local/report"] {
        assert!(review_page(&db,&binding,"task",3,"Отчёт",address,|_|panic!(),|_|panic!()).is_err());
    }
    assert!(review_page(&db,&binding,"task",3,"Отчёт",url,|_|false,|_|panic!()).is_err());
    assert!(review_page(&db,&binding,"task",3,"Отчёт",url,|_|true,
        |_|Ok(vec![public,Ipv4Addr::LOCALHOST])).is_err());
    assert!(review_page(&db,&binding,"task",3,"Отчёт",url,|_|{
        db.execute("UPDATE tasks SET status='cancelled'",[]).unwrap(); true
    },|_|panic!()).is_err());
}
