//! Local OpenAI-compatible embeddings. Only the application can select the provider.
use super::{checked, operate, ChatBinding, Entry, Operation, TaskStore};
use crate::{
    models::server::Server,
    transport::{http_client, read_response},
};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    server: String,
    model: String,
}

#[derive(Deserialize)]
struct Item {
    index: usize,
    embedding: Vec<f32>,
}
#[derive(Deserialize)]
struct Response {
    data: Vec<Item>,
}

#[derive(Serialize)]
pub struct Matches {
    pub(super) entries: Vec<Entry>,
    pub(super) semantic: bool,
}

type Error = Box<dyn std::error::Error + Send + Sync>;

async fn embed(
    client: &reqwest::Client,
    endpoint: &str,
    model: &str,
    inputs: &[&str],
    deadline: Instant,
) -> Result<Vec<Vec<f32>>, Error> {
    let timeout = deadline
        .checked_duration_since(Instant::now())
        .ok_or("timeout")?;
    let response = client
        .post(format!("{endpoint}/embeddings"))
        .timeout(timeout)
        .json(&serde_json::json!({"model":model,"input":inputs}))
        .send()
        .await?;
    let bytes = read_response(response, 4 * 1024 * 1024, "Модель").await?;
    let mut response: Response = serde_json::from_slice(&bytes)?;
    response.data.sort_unstable_by_key(|row| row.index);
    if response.data.len() != inputs.len() {
        return Err("missing embeddings".into());
    }
    let mut vectors = Vec::new();
    for (index, row) in response.data.into_iter().enumerate() {
        let norm = row
            .embedding
            .iter()
            .map(|&x| f64::from(x).powi(2))
            .sum::<f64>()
            .sqrt();
        if row.index != index
            || row.embedding.is_empty()
            || row.embedding.len() > 8192
            || !norm.is_finite()
            || norm == 0.
        {
            return Err("invalid embedding".into());
        }
        vectors.push(
            row.embedding
                .into_iter()
                .map(|x| (f64::from(x) / norm) as f32)
                .collect(),
        );
    }
    Ok(vectors)
}

async fn rank(db: &mut Connection, provider: &Provider, query: &str) -> Result<Vec<Entry>, Error> {
    checked(query)?;
    checked(&provider.model)?;
    if provider.model.len() > 256 {
        return Err("invalid model".into());
    }
    let server = Server::local(&provider.server)?;
    let endpoint = server.endpoint();
    let client = http_client(true, 4)?;
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut query_vectors = embed(&client, endpoint, &provider.model, &[query], deadline).await?;
    let needle = query_vectors.pop().ok_or("missing query")?;
    loop {
        let pending = {
            let mut stmt=db.prepare("SELECT f.id,f.text FROM facts f LEFT JOIN vectors v ON v.id=f.id AND v.endpoint=?1 AND v.model=?2 WHERE v.id IS NULL ORDER BY f.rowid LIMIT 16")?;
            let rows = stmt.query_map(params![endpoint, provider.model], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        if pending.is_empty() {
            break;
        }
        let inputs = pending
            .iter()
            .map(|(_, text)| checked(text).map(|(safe, _)| safe))
            .collect::<Result<Vec<_>, _>>()?;
        let vectors = embed(&client, endpoint, &provider.model, &inputs, deadline).await?;
        let tx = db.transaction()?;
        for ((id, text), vector) in pending.iter().zip(vectors) {
            if vector.len() != needle.len() {
                return Err("dimension mismatch".into());
            }
            let bytes: Vec<u8> = vector.iter().flat_map(|v| v.to_le_bytes()).collect();
            tx.execute("INSERT OR REPLACE INTO vectors SELECT id,?1,?2,?3 FROM facts WHERE id=?4 AND text=?5",params![endpoint,provider.model,bytes,id,text])?;
        }
        tx.commit()?;
    }
    let mut stmt=db.prepare("SELECT f.id,f.text,f.chat,v.vector,(SELECT label FROM memory_origin WHERE id=f.id LIMIT 1) FROM facts f JOIN vectors v ON f.id=v.id WHERE v.endpoint=?1 AND v.model=?2 ORDER BY f.rowid DESC")?;
    let mut rows = stmt.query(params![endpoint, provider.model])?;
    let mut scored = Vec::new();
    while let Some(row) = rows.next()? {
        let bytes: Vec<u8> = row.get(3)?;
        if bytes.len() != 4 * needle.len() {
            return Err("dimension mismatch".into());
        }
        let score = bytes
            .chunks_exact(4)
            .zip(&needle)
            .map(|(chunk, x)| f32::from_le_bytes(chunk.try_into().unwrap()) * x)
            .sum::<f32>();
        if score >= 0.5 {
            scored.push((
                score,
                Entry {
                    id: row.get(0)?,
                    text: row.get(1)?,
                    chat: row.get(2)?,
                    origin: row.get(4)?,
                },
            ));
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(scored
        .into_iter()
        .take(20)
        .map(|(_, entry)| entry)
        .collect())
}

#[tauri::command]
pub async fn chat_search_bot_memory(
    store: tauri::State<'_, TaskStore>,
    binding: ChatBinding,
    provider: Provider,
    query: String,
) -> Result<Matches, String> {
    search(&store, &binding, Some(&provider), query).await
}

pub(super) async fn search(
    store: &TaskStore,
    binding: &ChatBinding,
    provider: Option<&Provider>,
    query: String,
) -> Result<Matches, String> {
    let query = query.trim().to_owned();
    // Validate membership and initialize this bot's schema before any HTTP request.
    let search = || {
        operate(
            &store,
            &binding,
            Operation::Search {
                query: query.clone(),
            },
        )
    };
    let mut entries = search()?;
    if provider.is_none() || query.is_empty() || checked(&query).is_err() {
        return Ok(Matches {
            entries,
            semantic: false,
        });
    }
    let path = store
        .memory_path(&binding)
        .map_err(|_| "Привязка чата недоступна.")?;
    let mut db = Connection::open(path).map_err(|_| "Память недоступна.")?;
    let semantic = rank(&mut db, provider.unwrap(), &query).await;
    entries = search()?;
    let available = semantic.is_ok();
    for entry in semantic.unwrap_or_default() {
        // A concurrent edit/delete must not restore a stale semantic match.
        let current: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM facts WHERE id=?1 AND text=?2)",
                params![entry.id, entry.text],
                |r| r.get(0),
            )
            .map_err(|_| "Память недоступна.")?;
        if current && !entries.iter().any(|hit| hit.id == entry.id) {
            entries.push(entry)
        }
    }
    Ok(Matches {
        entries,
        semantic: available,
    })
}
