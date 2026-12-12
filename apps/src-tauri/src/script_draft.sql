CREATE TABLE IF NOT EXISTS bot_script_drafts (
    bot_id TEXT PRIMARY KEY REFERENCES registered_bots(bot_id),
    body TEXT NOT NULL CHECK(length(CAST(body AS BLOB)) <= 16384 AND instr(body,char(0))=0)
);
