//! The schema, and how an older database becomes it: one additive, idempotent `migrate`.

use super::Db;
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

/// The schema version this build writes; older databases are migrated on open.
pub const SCHEMA_VERSION: i64 = 19;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS session(id TEXT PRIMARY KEY, agent TEXT NOT NULL DEFAULT 'claude', project_dir TEXT, cwd TEXT, repo_root TEXT, title TEXT, title_source TEXT,
  first_prompt TEXT, started_at INTEGER, last_activity_at INTEGER, ended_at INTEGER,
  kind TEXT,
  parent_session_id TEXT, idea_id INTEGER,
  transcript_path TEXT, transcript_state TEXT,
  archive_path TEXT, git_branch TEXT, prompt_count INTEGER, reply_count INTEGER,
  last_user_text TEXT, last_assistant_text TEXT, recap TEXT, recap_at INTEGER,
  live_status TEXT, live_updated_at INTEGER, waiting_since INTEGER, waiting_note TEXT, waiting_prompt INTEGER,
  live_wait TEXT, remote_url TEXT, signals TEXT, live_loops TEXT,
  column_manual TEXT, column_manual_at INTEGER,
  ai_status TEXT, state_line TEXT, next_step TEXT, summary_at INTEGER, summary_input_hash TEXT,
  archived INTEGER NOT NULL DEFAULT 0, hidden INTEGER,
  tok_in INTEGER, tok_out INTEGER, tok_cw INTEGER, tok_cr INTEGER, tok_sub INTEGER, tok_last_id TEXT);
CREATE TABLE IF NOT EXISTS stream(id INTEGER PRIMARY KEY, session_id TEXT, kind TEXT, key TEXT, title TEXT, status TEXT, detail TEXT,
  link TEXT, sort INTEGER, updated_at INTEGER, UNIQUE(session_id, kind, key));
CREATE TABLE IF NOT EXISTS output(id INTEGER PRIMARY KEY, session_id TEXT, kind TEXT, value TEXT, url TEXT, first_seen_at INTEGER,
  UNIQUE(session_id, kind, value));
CREATE TABLE IF NOT EXISTS idea(id INTEGER PRIMARY KEY, title TEXT, notes TEXT, folder TEXT, created_at INTEGER, from_session_id TEXT,
  session_id TEXT, sort INTEGER, archived INTEGER NOT NULL DEFAULT 0, prompt TEXT, agent TEXT);
CREATE TABLE IF NOT EXISTS event(id INTEGER PRIMARY KEY, session_id TEXT, ts INTEGER, kind TEXT, payload TEXT);
CREATE TABLE IF NOT EXISTS cursor(path TEXT PRIMARY KEY, size INTEGER, mtime INTEGER, offset INTEGER, marker TEXT);
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS jira_cand(session_id TEXT, key TEXT, ts INTEGER, PRIMARY KEY(session_id, key));
CREATE TABLE IF NOT EXISTS jira_evidence(prefix TEXT, kind TEXT, session_id TEXT, PRIMARY KEY(prefix, kind, session_id));
CREATE TABLE IF NOT EXISTS worked_hour(session_id TEXT, hour INTEGER, prompts INTEGER, events INTEGER, active_ms INTEGER,
  PRIMARY KEY(session_id, hour)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS worked_state(session_id TEXT PRIMARY KEY, last_ts INTEGER, unreadable INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS loose(session_id TEXT, key TEXT PRIMARY KEY, kind TEXT, line TEXT, detail TEXT, since_ms INTEGER, found_at INTEGER);
CREATE TABLE IF NOT EXISTS loose_ignore(key TEXT PRIMARY KEY, at INTEGER);
CREATE INDEX IF NOT EXISTS idx_loose_session ON loose(session_id);
CREATE TABLE IF NOT EXISTS night_run(id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, idea_id INTEGER, session_id TEXT,
  agent TEXT NOT NULL, switch_ok INTEGER NOT NULL DEFAULT 0, folder TEXT NOT NULL, prompt TEXT NOT NULL, night TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'planned', why TEXT, limit_kind TEXT, limit_value INTEGER, run_session_id TEXT, pid INTEGER,
  pid_start INTEGER, worktree TEXT, branch TEXT, base_ref TEXT, started_at INTEGER, ended_at INTEGER, report TEXT,
  diff_stat TEXT, created_at INTEGER NOT NULL, isolation TEXT);
CREATE INDEX IF NOT EXISTS idx_night_status ON night_run(status);
CREATE INDEX IF NOT EXISTS idx_night_session ON night_run(run_session_id);
CREATE TABLE IF NOT EXISTS usage_day(session_id TEXT NOT NULL, day TEXT NOT NULL, model TEXT NOT NULL,
  tok_in INTEGER NOT NULL DEFAULT 0, tok_out INTEGER NOT NULL DEFAULT 0, tok_cw INTEGER NOT NULL DEFAULT 0, tok_cr INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(session_id, day, model)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_usage_day_day ON usage_day(day);
CREATE TABLE IF NOT EXISTS usage_state(session_id TEXT PRIMARY KEY, unreadable INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS turn(session_id TEXT NOT NULL, ts INTEGER NOT NULL, kind TEXT NOT NULL, n INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS idx_turn_session_ts ON turn(session_id, ts);
CREATE INDEX IF NOT EXISTS idx_turn_kind_ts ON turn(kind, ts);
CREATE TABLE IF NOT EXISTS turn_state(session_id TEXT PRIMARY KEY, unreadable INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS correction(session_id TEXT NOT NULL, prompt_ts INTEGER NOT NULL, verdict TEXT, phrase TEXT, model TEXT,
  judged_at INTEGER, input_hash TEXT, PRIMARY KEY(session_id, prompt_ts)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS idle_span(start_ms INTEGER PRIMARY KEY, end_ms INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS tool_day(session_id TEXT NOT NULL, day TEXT NOT NULL, agent TEXT NOT NULL, tool TEXT NOT NULL, sub INTEGER NOT NULL DEFAULT 0,
  calls INTEGER NOT NULL DEFAULT 0, errors INTEGER NOT NULL DEFAULT 0, blocked INTEGER NOT NULL DEFAULT 0, declined INTEGER NOT NULL DEFAULT 0,
  interrupted INTEGER NOT NULL DEFAULT 0, unknown INTEGER NOT NULL DEFAULT 0, out_bytes INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(session_id, day, tool, sub)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_tool_day_day ON tool_day(day);
CREATE TABLE IF NOT EXISTS program_day(session_id TEXT NOT NULL, day TEXT NOT NULL, program TEXT NOT NULL, lines INTEGER NOT NULL DEFAULT 0,
  starts INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(session_id, day, program)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS context_seen(session_id TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL, items INTEGER NOT NULL DEFAULT 1,
  chars INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(session_id, kind, name)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS tool_state(session_id TEXT PRIMARY KEY, unreadable INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS decision_state(session_id TEXT PRIMARY KEY, messages INTEGER NOT NULL, at INTEGER NOT NULL,
  last_chars INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS memory_day(day TEXT NOT NULL, agent TEXT NOT NULL, store TEXT NOT NULL, lines INTEGER NOT NULL DEFAULT 0,
  bytes INTEGER NOT NULL DEFAULT 0, files INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(day, agent, store)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_stream_session ON stream(session_id);
CREATE INDEX IF NOT EXISTS idx_output_session ON output(session_id);
CREATE INDEX IF NOT EXISTS idx_event_session ON event(session_id);
CREATE VIRTUAL TABLE IF NOT EXISTS session_fts USING fts5(session_id UNINDEXED, title, prompts, replies, extra,
  tokenize='porter unicode61 remove_diacritics 2');
CREATE VIRTUAL TABLE IF NOT EXISTS session_fts_vocab USING fts5vocab(session_fts, 'row');
"#;

impl Db {
    pub(super) fn migrate(&self) -> Result<()> {
        self.conn.execute_batch(SCHEMA).context("creating schema")?;
        let cur: i64 = self
            .meta_get("schema_version")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        // v3: manual hide override (NULL = the rule decides, 1 = hidden, 0 = shown).
        let has_hidden = self
            .conn
            .prepare("SELECT 1 FROM pragma_table_info('session') WHERE name='hidden'")?
            .exists([])?;
        if !has_hidden {
            self.add_column("session", "hidden INTEGER")?;
        }
        // v4: token counts per session (tok_sub = sub-agent total, tok_last_id = last message id counted).
        for col in [
            "tok_in",
            "tok_out",
            "tok_cw",
            "tok_cr",
            "tok_sub",
            "tok_last_id",
        ] {
            let has = self
                .conn
                .prepare("SELECT 1 FROM pragma_table_info('session') WHERE name=?1")?
                .exists([col])?;
            if !has {
                let ty = if col == "tok_last_id" {
                    "TEXT"
                } else {
                    "INTEGER"
                };
                self.add_column("session", &format!("{col} {ty}"))?;
            }
        }
        // v5: an idea's first message to the agent, apart from its notes (which are never sent).
        let has_prompt = self
            .conn
            .prepare("SELECT 1 FROM pragma_table_info('idea') WHERE name='prompt'")?
            .exists([])?;
        if !has_prompt {
            self.add_column("idea", "prompt TEXT")?;
        }
        // v6: what a waiting session asks of you, from the hooks; v7: whether a prompt stops
        // the agent mid-task until you answer it.
        for (col, ty) in [("waiting_note", "TEXT"), ("waiting_prompt", "INTEGER")] {
            let has = self
                .conn
                .prepare("SELECT 1 FROM pragma_table_info('session') WHERE name=?1")?
                .exists([col])?;
            if !has {
                self.add_column("session", &format!("{col} {ty}"))?;
            }
        }
        // v8: which agent a session belongs to (every earlier row is Claude Code's), and which
        // agent an idea starts in (NULL = the default agent).
        let has_agent = self
            .conn
            .prepare("SELECT 1 FROM pragma_table_info('session') WHERE name='agent'")?
            .exists([])?;
        if !has_agent {
            self.add_column("session", "agent TEXT NOT NULL DEFAULT 'claude'")?;
        }
        let has_idea_agent = self
            .conn
            .prepare("SELECT 1 FROM pragma_table_info('idea') WHERE name='agent'")?
            .exists([])?;
        if !has_idea_agent {
            self.add_column("idea", "agent TEXT")?;
        }
        // v9: a cursor keeps the marker an adapter hands back at its next read, where it kept a
        // byte offset. Every earlier row gets its offset as text, which is what Claude Code's
        // marker is, so nothing is read again.
        let has_marker = self
            .conn
            .prepare("SELECT 1 FROM pragma_table_info('cursor') WHERE name='marker'")?
            .exists([])?;
        if !has_marker {
            self.add_column("cursor", "marker TEXT")?;
        }
        // v10: why a live session waits, its remote control link, and the background tasks and
        // loops it runs (JSON lists, NULL when there are none).
        for col in ["live_wait", "remote_url", "signals", "live_loops"] {
            let has = self
                .conn
                .prepare("SELECT 1 FROM pragma_table_info('session') WHERE name=?1")?
                .exists([col])?;
            if !has {
                self.add_column("session", &format!("{col} TEXT"))?;
            }
        }
        if cur < 9 {
            self.conn.execute(
                "UPDATE cursor SET marker=CAST(offset AS TEXT) WHERE marker IS NULL",
                [],
            )?;
        }
        // v11: a date to check on a session or an idea, with a note and the time you were told.
        for table in ["session", "idea"] {
            for (col, ty) in [
                ("remind_at", "INTEGER"),
                ("remind_note", "TEXT"),
                ("remind_notified_at", "INTEGER"),
            ] {
                let has = self
                    .conn
                    .prepare(&format!(
                        "SELECT 1 FROM pragma_table_info('{table}') WHERE name=?1"
                    ))?
                    .exists([col])?;
                if !has {
                    self.add_column(table, &format!("{col} {ty}"))?;
                }
            }
        }
        // v12: `worked_hour` and `worked_state` (the work timeline) are created with the schema
        // above. Nothing is read again for them: sessions without a timeline are counted by
        // `worked::backfill`, from their timestamps only.
        // v13: `session_fts` stems words (`porter`), so "tokens" finds "token". An older table is
        // copied into the new one, row for row; nothing is read from a transcript again. The
        // `porter` tokenizer is part of SQLite, so 0.2.x still reads the result.
        self.stem_session_fts()?;
        // v14: `loose` and `loose_ignore` (what a session left behind) are created with the schema
        // above; they start empty and the daemon fills `loose` at its next scan.
        // v15: `usage_day` and `usage_state` (usage by day and model) are created with the schema
        // above. Nothing is read again for them: sessions without usage are counted by
        // `usage::backfill`, from the token fields of their transcripts only.
        // v16: `night_run` (planned and finished night-shift runs) is created with the schema above;
        // it starts empty and nothing is read again.
        // v17 also gives `night_run` its `isolation` column (`worktree` or `copy`; NULL = worktree).
        // `night_run` is new in this release, so the column joins schema 17 instead of a new
        // version; a table made before it was added gets the column here.
        let has_iso = self
            .conn
            .prepare("SELECT 1 FROM pragma_table_info('night_run') WHERE name='isolation'")?
            .exists([])?;
        if !has_iso {
            self.add_column("night_run", "isolation TEXT")?;
        }
        // v17: where a session was started. Both columns are NULL until `scan::origin` has looked
        // at the session (it reads the first lines of its transcript, nothing else); `origin_raw`
        // is '' once looked at and nothing was found.
        for col in ["origin", "origin_raw"] {
            let has = self
                .conn
                .prepare("SELECT 1 FROM pragma_table_info('session') WHERE name=?1")?
                .exists([col])?;
            if !has {
                self.add_column("session", &format!("{col} TEXT"))?;
            }
        }
        // v18: `turn` and `turn_state` (when the user and the agent took their turns), `correction`
        // and `idle_span` (for the steering clock) are created with the schema above. They start
        // empty; sessions without turns get them from `turns::backfill`, from their transcripts.
        // A build of 18 that stored the turns of sessions outside the index is cleaned once.
        if self.meta_get("turns_unindexed_dropped")?.is_none() {
            crate::turns::store::drop_unindexed(&self.conn)?;
            self.meta_set("turns_unindexed_dropped", "1")?;
        }
        // v19: `tool_day`, `program_day`, `context_seen`, `tool_state` and `memory_day` (what the
        // sessions did and carried) are created with the schema above. They start empty; sessions
        // without tool calls get them from `tools::backfill`, from their transcripts. An older build
        // ignores them. `decision_state` (how many messages of a session the decisions pass has
        // read) is created empty with them and filled by a later part.
        // `program_day.starts` is in the CREATE TABLE above and not added to an existing table:
        // schema 19 is not released yet, so only a development build of it lacks the column.
        // `decision_state.last_chars` (how long the last turn it read was) came after the table:
        // a development build of 19 gets the column, 0 meaning it is not known.
        let has = self
            .conn
            .prepare("SELECT 1 FROM pragma_table_info('decision_state') WHERE name='last_chars'")?
            .exists([])?;
        if !has {
            self.add_column("decision_state", "last_chars INTEGER NOT NULL DEFAULT 0")?;
        }
        if cur == 1 || (cur > 0 && cur < 4) {
            // v2 keeps pending tool_use ids and Jira candidates, v4 token counts: re-read every
            // transcript once.
            self.conn.execute("DELETE FROM cursor", [])?;
        }
        if cur < SCHEMA_VERSION {
            self.meta_set("schema_version", &SCHEMA_VERSION.to_string())?;
        }
        Ok(())
    }

    /// Move `session_fts` to the stemming tokenizer when it does not use it yet. The check and the
    /// copy run in one write transaction, so a second process that opened the same old file waits,
    /// sees the new table and does nothing.
    pub(super) fn stem_session_fts(&self) -> Result<()> {
        let stems = |c: &Connection| -> Result<bool> {
            let sql: Option<String> = c
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE name='session_fts'",
                    [],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(sql.is_none_or(|s| s.contains("porter")))
        };
        if stems(&self.conn)? {
            return Ok(());
        }
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        if stems(&tx)? {
            return Ok(());
        }
        tx.execute_batch(
            "DROP TABLE IF EXISTS session_fts_new;
             CREATE VIRTUAL TABLE session_fts_new USING fts5(session_id UNINDEXED, title, prompts, replies, extra,
               tokenize='porter unicode61 remove_diacritics 2');
             INSERT INTO session_fts_new(rowid, session_id, title, prompts, replies, extra)
               SELECT rowid, session_id, title, prompts, replies, extra FROM session_fts;
             DROP TABLE IF EXISTS session_fts_vocab;
             DROP TABLE session_fts;
             ALTER TABLE session_fts_new RENAME TO session_fts;
             CREATE VIRTUAL TABLE session_fts_vocab USING fts5vocab(session_fts, 'row');",
        )
        .context("moving session_fts to the stemming tokenizer")?;
        tx.commit()?;
        Ok(())
    }

    /// Add a column. Another process that opened the same old file a moment earlier may have
    /// added it already; that is the state wanted, so it is not an error.
    pub(super) fn add_column(&self, table: &str, decl: &str) -> Result<()> {
        match self
            .conn
            .execute(&format!("ALTER TABLE {table} ADD COLUMN {decl}"), [])
        {
            Err(e) if e.to_string().contains("duplicate column name") => Ok(()),
            r => r
                .map(|_| ())
                .with_context(|| format!("adding {table}.{decl}")),
        }
    }
}
