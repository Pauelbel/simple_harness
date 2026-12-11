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
        tx.execute_batch(CATALOG)?;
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
        // One publication stream per publisher and exact title. rowid orders immutable inserts.
        let mut stmt = db.prepare(
            "SELECT v.id,v.name,v.description FROM local_text_skill_versions v
            JOIN (SELECT MAX(rowid) newest FROM local_text_skill_versions
                  WHERE contract=1 GROUP BY owner,name) ON v.rowid=newest ORDER BY v.rowid DESC",
        )?;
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
            db.query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='local_text_skill_versions'",
                [],
                |r| r.get::<_, i64>(0)
            )?,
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
        Ok(())
    }
}
