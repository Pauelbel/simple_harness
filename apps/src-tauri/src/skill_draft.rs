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

#[derive(Debug, PartialEq)]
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
}
