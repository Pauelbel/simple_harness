// Host-only. Bindings come from the registered chat context, never skill input.
use super::*;

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS bot_skill_drafts (
    bot_id TEXT PRIMARY KEY REFERENCES registered_bots(bot_id),
    name TEXT NOT NULL, description TEXT NOT NULL, body TEXT NOT NULL
)";
const SAVE: &str = "INSERT INTO bot_skill_drafts(bot_id,name,description,body)
    SELECT bot_id,?3,?4,?5 FROM registered_chats WHERE bot_id=?1 AND chat_id=?2
    ON CONFLICT(bot_id) DO UPDATE SET name=excluded.name,
    description=excluded.description, body=excluded.body";
const READ: &str = "SELECT name,description,body FROM bot_skill_drafts
    JOIN registered_chats USING(bot_id) WHERE bot_id=?1 AND chat_id=?2";

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkillDraft {
    pub name: String,
    pub description: String,
    pub body: String,
}

impl TaskStore {
    pub(crate) fn save_skill_draft(&self, owner: &ChatBinding, draft: &SkillDraft) -> Result<()> {
        if draft.name.trim().is_empty()
            || draft.name.chars().count() > 60
            || draft.description.chars().count() > 2000
            || draft.body.chars().count() > 8000
        {
            return Err("Invalid skill draft".into());
        }
        let mut db = self.open()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(SCHEMA)?;
        let changed = tx.execute(
            SAVE,
            params![
                owner.bot_id,
                owner.chat_id,
                draft.name,
                draft.description,
                draft.body
            ],
        )?;
        if changed != 1 {
            return Err("Unknown bot/chat binding".into());
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn skill_draft(&self, owner: &ChatBinding) -> Result<Option<SkillDraft>> {
        if !self.0.try_exists()? {
            return Ok(None);
        }
        let db = Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='bot_skill_drafts')",
            [],
            |r| r.get(0),
        )?;
        if !exists {
            return Ok(None);
        }
        Ok(db
            .query_row(READ, params![owner.bot_id, owner.chat_id], |r| {
                Ok(SkillDraft {
                    name: r.get(0)?,
                    description: r.get(1)?,
                    body: r.get(2)?,
                })
            })
            .optional()?)
    }
}

// An in-process, single-use review. No command or model tool can construct it.
pub(crate) struct SkillCandidate {
    owner: String,
    pub(crate) checkpoint: String,
    pub(crate) draft: SkillDraft,
}

const CATALOG: &str = "CREATE TABLE IF NOT EXISTS local_text_skill_versions (
    id TEXT PRIMARY KEY, owner TEXT NOT NULL, contract INTEGER NOT NULL CHECK(contract=1),
    name TEXT NOT NULL, description TEXT NOT NULL, body TEXT NOT NULL
)";

pub(super) fn ensure_catalog(db: &Connection) -> Result<()> {
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='text_skill_heads')",
        [],
        |r| r.get(0),
    )?;
    if !exists {
        db.execute_batch(CATALOG)?;
        db.execute_batch("CREATE TABLE text_skill_heads(
            owner TEXT NOT NULL, name TEXT NOT NULL, id TEXT NOT NULL REFERENCES local_text_skill_versions(id),
            revision TEXT NOT NULL, PRIMARY KEY(owner,name));
            INSERT INTO text_skill_heads(owner,name,id,revision)
            SELECT owner,name,id,id FROM local_text_skill_versions WHERE rowid IN
            (SELECT max(rowid) FROM local_text_skill_versions WHERE contract=1 GROUP BY owner,name)")?;
    }
    Ok(())
}

#[derive(Serialize)]
pub(crate) struct VersionHistory {
    pub(crate) revision: String,
    pub(crate) previous: Vec<String>,
}

impl TaskStore {
    pub(crate) fn version_history(
        &self,
        binding: &ChatBinding,
        current: &str,
    ) -> Result<Option<VersionHistory>> {
        let db = self.open()?;
        let mut stmt = db.prepare(
            "SELECT h.revision,v.id FROM text_skill_heads h
            JOIN registered_chats c ON c.bot_id=h.owner
            JOIN local_text_skill_versions active ON active.id=h.id
            JOIN local_text_skill_versions v ON v.owner=h.owner AND v.name=h.name
            WHERE c.bot_id=?1 AND c.chat_id=?2 AND h.id=?3 AND v.contract=1 AND v.rowid<active.rowid
            ORDER BY v.rowid DESC",
        )?;
        let mut rows = stmt.query(params![binding.bot_id, binding.chat_id, current])?;
        let mut history = None;
        while let Some(row) = rows.next()? {
            let revision: String = row.get(0)?;
            history
                .get_or_insert_with(|| VersionHistory {
                    revision,
                    previous: Vec::new(),
                })
                .previous
                .push(row.get(1)?);
        }
        Ok(history)
    }

    pub(crate) fn restore_version(
        &self,
        binding: &ChatBinding,
        current: &str,
        target: &str,
        revision: &str,
    ) -> Result<bool> {
        let db = self.open()?;
        Ok(db.execute("UPDATE text_skill_heads AS h SET id=?4,revision=lower(hex(randomblob(16)))
            WHERE owner=?1 AND id=?3 AND revision=?5
            AND EXISTS(SELECT 1 FROM registered_chats WHERE bot_id=?1 AND chat_id=?2)
            AND EXISTS(SELECT 1 FROM local_text_skill_versions v JOIN local_text_skill_versions active ON active.id=h.id
              WHERE v.id=?4 AND v.owner=h.owner AND v.name=h.name AND v.contract=1 AND v.rowid<active.rowid)",
            params![binding.bot_id,binding.chat_id,current,target,revision])?==1)
    }
}

impl TaskStore {
    pub(crate) fn prepare_skill_candidate(&self, owner: &ChatBinding) -> Result<SkillCandidate> {
        let draft = self.skill_draft(owner)?.ok_or("No skill draft")?;
        if draft.body.trim().is_empty() {
            return Err("Empty skill instruction".into());
        }
        Ok(SkillCandidate {
            owner: owner.bot_id.clone(),
            checkpoint: uuid::Uuid::new_v4().to_string(),
            draft,
        })
    }

    pub(crate) fn decide_skill_candidate(
        &self,
        owner: &ChatBinding,
        candidate: SkillCandidate,
        decision: PermissionDecision,
    ) -> Result<bool> {
        let PermissionDecision::Approved { checkpoint } = decision else {
            return Ok(false);
        };
        if owner.bot_id != candidate.owner || checkpoint != candidate.checkpoint {
            return Err("Wrong skill approval".into());
        }
        let mut db =
            Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let draft = candidate.draft;
        let current: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM bot_skill_drafts JOIN registered_chats USING(bot_id)
             WHERE bot_id=?1 AND chat_id=?2 AND name=?3 AND description=?4 AND body=?5)",
            params![
                owner.bot_id,
                owner.chat_id,
                draft.name,
                draft.description,
                draft.body
            ],
            |r| r.get(0),
        )?;
        if !current {
            return Err("Skill draft changed or chat is unavailable".into());
        }

        ensure_catalog(&tx)?;
        let inserted = tx.execute(
            "INSERT INTO local_text_skill_versions(id,owner,contract,name,description,body)
             SELECT ?1,?2,1,?3,?4,?5 WHERE NOT EXISTS (
             SELECT 1 FROM local_text_skill_versions WHERE owner=?2 AND contract=1
             AND name=?3 AND description=?4 AND body=?5)",
            params![
                checkpoint,
                owner.bot_id,
                draft.name,
                draft.description,
                draft.body
            ],
        )?;
        if inserted == 1 {
            tx.execute(
                "INSERT INTO text_skill_heads(owner,name,id,revision) VALUES (?1,?2,?3,?3)
                ON CONFLICT(owner,name) DO UPDATE SET id=excluded.id,revision=excluded.revision",
                params![owner.bot_id, draft.name, checkpoint],
            )?;
        }
        tx.commit()?;
        Ok(inserted == 1)
    }
}

#[derive(Serialize)]
pub(crate) struct PublishedVersion {
    id: String,
    name: String,
    description: String,
}

impl TaskStore {
    fn catalog_reader(&self) -> Result<Option<Connection>> {
        if !self.0.try_exists()? {
            return Ok(None);
        }
        let db = Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='local_text_skill_versions')",
            [], |r| r.get(0))?;
        Ok(exists.then_some(db))
    }

    pub(crate) fn latest_text_versions(&self, query: &str) -> Result<Vec<PublishedVersion>> {
        if query.chars().count() > 160 {
            return Err("Long query".into());
        }
        let Some(db) = self.catalog_reader()? else {
            return Ok(Vec::new());
        };
        Self::published_metadata(&db, query)
    }

    pub(super) fn published_metadata(
        db: &Connection,
        query: &str,
    ) -> Result<Vec<PublishedVersion>> {
        let migrated: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='text_skill_heads')",
            [],
            |r| r.get(0),
        )?;
        let sql = if migrated {
            include_str!("published_metadata.sql")
        } else {
            "SELECT id,name,description FROM local_text_skill_versions WHERE rowid IN
            (SELECT max(rowid) FROM local_text_skill_versions WHERE contract=1 GROUP BY owner,name) ORDER BY rowid DESC"
        };
        let mut stmt = db.prepare(sql)?;
        let words = query.to_lowercase();
        let mut rows = stmt.query([])?;
        let mut result = Vec::new();
        while let Some(row) = rows.next()? {
            let version = PublishedVersion {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
            };
            let haystack = format!("{} {}", version.name, version.description).to_lowercase();
            if words.split_whitespace().all(|word| haystack.contains(word)) {
                result.push(version);
                if result.len() == 20 {
                    break;
                }
            }
        }
        Ok(result)
    }

    pub(crate) fn task_skill_choices(
        &self,
        binding: &ChatBinding,
    ) -> Result<Vec<PublishedVersion>> {
        let db = self.open()?;
        let mut stmt=db.prepare("SELECT v.id,v.name,v.description FROM registered_chats c
            JOIN text_skill_heads h ON h.owner=c.bot_id JOIN local_text_skill_versions v ON v.id=h.id
            WHERE c.bot_id=?1 AND c.chat_id=?2 AND v.owner=c.bot_id AND v.contract=1 ORDER BY v.name")?;
        let rows = stmt.query_map(params![binding.bot_id, binding.chat_id], |r| {
            Ok(PublishedVersion {
                id: r.get(0)?,
                name: r.get(1)?,
                description: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub(crate) fn pinned_skill_body(
        &self,
        binding: &ChatBinding,
        request: &str,
    ) -> Result<Option<String>> {
        let db = Connection::open_with_flags(&self.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let (selected,body):(Option<String>,Option<String>)=db.query_row(
            "SELECT json_extract(t.snapshot,'$.selected_text_version'),v.body FROM tasks t
             JOIN registered_chats c USING(bot_id,chat_id)
             LEFT JOIN local_text_skill_versions v ON v.id=json_extract(t.snapshot,'$.selected_text_version')
             AND v.owner=t.bot_id AND v.contract=1 AND length(CAST(v.body AS BLOB)) BETWEEN 1 AND 4096
             AND EXISTS (SELECT 1 FROM json_each(t.snapshot,'$.text_skill_versions') p WHERE p.value=v.id)
             WHERE t.bot_id=?1 AND t.chat_id=?2 AND t.request_id=?3 AND t.status='running'",
             params![binding.bot_id,binding.chat_id,request],|r|Ok((r.get(0)?,r.get(1)?)))?;
        if selected.is_some() && body.is_none() {
            return Err("Закреплённая версия недоступна.".into());
        }
        Ok(body)
    }

    pub(crate) fn open_text_version(&self, id: &str) -> Result<Option<SkillDraft>> {
        let Some(db) = self.catalog_reader()? else {
            return Ok(None);
        };
        Ok(db.query_row("SELECT name,description,body FROM local_text_skill_versions WHERE id=?1 AND contract=1",
            [&id], |r| Ok(SkillDraft{name:r.get(0)?,description:r.get(1)?,body:r.get(2)?})).optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_follow_registered_bot_across_chats() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = TaskStore::in_app_data(dir.path().into());
        let register = || store.register_new_bot(|| Ok(Some(dir.path().into())));
        let a = register()?.unwrap();
        let b = register()?.unwrap();
        let sibling = store.register_sibling_chat(&a)?;
        let mixed = ChatBinding {
            bot_id: a.bot_id.clone(),
            chat_id: b.chat_id.clone(),
        };
        let mut draft = SkillDraft {
            name: "Private".into(),
            description: String::new(),
            body: "first".into(),
        };
        store.save_skill_draft(&a, &draft)?;
        draft.body = "second".into();
        assert!(store.save_skill_draft(&mixed, &draft).is_err());
        assert!(store.skill_draft(&mixed)?.is_none());
        assert!(store.skill_draft(&b)?.is_none());
        assert_eq!(store.skill_draft(&sibling)?.unwrap().body, "first");
        store.save_skill_draft(&sibling, &draft)?;
        let reopened = TaskStore::in_app_data(dir.path().into());
        assert_eq!(reopened.skill_draft(&a)?, Some(draft));
        Ok(())
    }
    #[test]
    fn catalog_requires_exact_owner_decision_and_preserves_versions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = TaskStore::in_app_data(dir.path().into());
        let a = store
            .register_new_bot(|| Ok(Some(dir.path().into())))?
            .unwrap();
        let b = store
            .register_new_bot(|| Ok(Some(dir.path().into())))?
            .unwrap();
        let mut draft = SkillDraft {
            name: "Fixture".into(),
            description: "Text".into(),
            body: "one".into(),
        };
        store.save_skill_draft(&a, &draft)?;
        let prepare = || store.prepare_skill_candidate(&a);
        let approve = |binding: &ChatBinding, candidate: SkillCandidate| {
            let checkpoint = candidate.checkpoint.clone();
            store.decide_skill_candidate(
                binding,
                candidate,
                PermissionDecision::Approved { checkpoint },
            )
        };
        let denied = prepare()?;
        let checkpoint = denied.checkpoint.clone();
        assert!(!store.decide_skill_candidate(
            &a,
            denied,
            PermissionDecision::Denied {
                checkpoint,
                reason: "no".into()
            }
        )?);
        assert!(approve(&b, prepare()?).is_err());
        assert!(store
            .decide_skill_candidate(
                &a,
                prepare()?,
                PermissionDecision::Approved {
                    checkpoint: "wrong".into()
                }
            )
            .is_err());
        let stale = prepare()?;
        draft.body = "two".into();
        store.save_skill_draft(&a, &draft)?;
        assert!(approve(&a, stale).is_err());
        let db = store.open()?;
        assert_eq!(
            db.query_row("SELECT count(*) FROM local_text_skill_versions", [], |r| {
                r.get::<_, i64>(0)
            })?,
            0
        );
        let first = prepare()?;
        let id = first.checkpoint.clone();
        assert!(approve(&a, first)?);
        assert!(!approve(&a, prepare()?)?);
        draft.body = "three".into();
        store.save_skill_draft(&a, &draft)?;
        assert!(approve(&a, prepare()?)?);
        assert_eq!(
            db.query_row(
                "SELECT body FROM local_text_skill_versions WHERE id=?1 AND contract=1",
                [&id],
                |r| r.get::<_, String>(0)
            )?,
            "two"
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM local_text_skill_versions", [], |r| {
                r.get::<_, i64>(0)
            })?,
            2
        );
        let latest = store.latest_text_versions("fixture")?;
        assert_eq!(latest.len(), 1);
        assert_eq!(
            store.open_text_version(&latest[0].id)?.unwrap().body,
            "three"
        );
        assert_eq!(store.open_text_version(&id)?.unwrap().body, "two");
        assert!(!serde_json::to_value(&latest[0])?
            .as_object()
            .unwrap()
            .contains_key("body"));
        let active = &latest[0].id;
        let history = store.version_history(&a, active)?.unwrap();
        assert_eq!(history.previous, vec![id.clone()]);
        assert!(!store.restore_version(&b, active, &id, &history.revision)?);
        assert!(!store.restore_version(&a, active, &id, "stale")?);
        assert!(store.restore_version(&a, active, &id, &history.revision)?);
        assert!(!store.restore_version(&a, active, &id, &history.revision)?);
        assert_eq!(store.latest_text_versions("fixture")?[0].id, id);
        assert_eq!(store.skill_draft(&a)?.unwrap(), draft);
        assert_eq!(store.open_text_version(active)?.unwrap().body, "three");
        Ok(())
    }
}
