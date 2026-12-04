//! SQLite storage (`%APPDATA%\aura-desktop\aura.db`, docs/ARCHITECTURE.md "حافظه"): every message of the
//! conversation (kept forever, until the user clears it), the facts Aura learned, the running summary and a
//! few markers that say how far the memory pass got.
//!
//! Message ids never repeat (AUTOINCREMENT), so the markers stay valid while messages are added.
//!
//! Markers (all message ids; 0 = none):
//! - `window_after`: messages up to here are no longer sent to the model word for word.
//! - `summary_upto`: messages up to here are covered by the summary. `window_after > summary_upto` means
//!   some messages left the window without being summarized yet ("pending summary").
//! - `facts_upto`: messages up to here were read for facts.
//!
//! Reminders (phase 5, the `reminder` tool) live here too: one database for everything Aura keeps. They are
//! not part of the memory and survive "پاک کردن همه‌چیز".
//!
//! All calls are short and synchronous (one small local database); a `Mutex` makes the store `Sync`.

use super::facts::{Category, Fact, FactSource};
use crate::ai::types::Role;
use crate::chat::HistoryEntry;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{fs, path::Path, sync::Mutex};

/// 2: reminders (phase 5).
const SCHEMA_VERSION: i64 = 2;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS messages (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  uid TEXT NOT NULL UNIQUE,
  role TEXT NOT NULL,
  content TEXT NOT NULL,
  partial INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS facts (
  id INTEGER PRIMARY KEY,
  content TEXT NOT NULL,
  category TEXT NOT NULL DEFAULT 'other',
  importance INTEGER NOT NULL DEFAULT 3,
  source TEXT NOT NULL DEFAULT 'pass',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS kv (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS reminders (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  text TEXT NOT NULL,
  due_at INTEGER NOT NULL,
  created_at INTEGER NOT NULL,
  status TEXT NOT NULL DEFAULT 'pending',
  fired_at INTEGER
);
CREATE INDEX IF NOT EXISTS reminders_pending ON reminders (status, due_at);
";

const K_WINDOW_AFTER: &str = "window_after";
const K_SUMMARY_UPTO: &str = "summary_upto";
const K_FACTS_UPTO: &str = "facts_upto";
const K_SUMMARY: &str = "summary";
const K_LAST_PASS: &str = "last_pass_at";
/// Bumped whenever the conversation is deleted: a memory pass that started before must not write.
const K_EPOCH: &str = "epoch";

pub type DbResult<T> = Result<T, rusqlite::Error>;

/// How far the memory pass got (see the module docs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Markers {
    pub window_after: i64,
    pub summary_upto: i64,
    pub facts_upto: i64,
}

/// A reminder set with the `reminder` tool. Times are unix ms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: i64,
    pub text: String,
    pub due_at: i64,
    pub created_at: i64,
}

/// A stored message with its database id.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredMessage {
    pub id: i64,
    pub entry: HistoryEntry,
}

pub struct Store {
    conn: Mutex<Connection>,
}

fn role_str(role: Role) -> &'static str {
    match role {
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::System => "system",
        Role::Tool => "tool",
    }
}

fn role_from(s: &str) -> Role {
    match s {
        "assistant" => Role::Assistant,
        "system" => Role::System,
        _ => Role::User,
    }
}

fn row_to_message(row: &rusqlite::Row<'_>) -> DbResult<StoredMessage> {
    let role: String = row.get(2)?;
    let partial: i64 = row.get(4)?;
    Ok(StoredMessage {
        id: row.get(0)?,
        entry: HistoryEntry { id: row.get(1)?, role: role_from(&role), text: row.get(3)?, ts: row.get(5)?, partial: partial != 0 },
    })
}

fn row_to_reminder(row: &rusqlite::Row<'_>) -> DbResult<Reminder> {
    Ok(Reminder { id: row.get(0)?, text: row.get(1)?, due_at: row.get(2)?, created_at: row.get(3)? })
}

fn row_to_fact(row: &rusqlite::Row<'_>) -> DbResult<Fact> {
    let category: String = row.get(2)?;
    let source: String = row.get(4)?;
    let importance: i64 = row.get(3)?;
    Ok(Fact {
        id: row.get(0)?,
        text: row.get(1)?,
        category: Category::parse(&category),
        importance: importance.clamp(1, 5) as u8,
        source: FactSource::parse(&source),
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

impl Store {
    fn init(conn: Connection) -> DbResult<Self> {
        // WAL: a crash mid-write never corrupts the file; NORMAL is safe with WAL and much faster.
        let _mode: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            eprintln!("[aura] memory: database version {version} is newer than this app ({SCHEMA_VERSION}); using it anyway");
        }
        conn.execute_batch(SCHEMA.trim())?;
        if version < SCHEMA_VERSION {
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Self { conn: Mutex::new(conn) })
    }

    /// Opens (or creates) the database. A file that can't be opened is kept as `.bad` and a new one is made.
    pub fn open(path: &Path) -> DbResult<Self> {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        match Connection::open(path).and_then(Self::init) {
            Ok(s) => Ok(s),
            Err(e) => {
                eprintln!("[aura] memory: cannot open {} ({e}); starting a new database", path.display());
                let _ = fs::rename(path, path.with_extension("db.bad"));
                let _ = fs::remove_file(path.with_extension("db-wal"));
                let _ = fs::remove_file(path.with_extension("db-shm"));
                Connection::open(path).and_then(Self::init)
            }
        }
    }

    pub fn open_in_memory() -> DbResult<Self> {
        Connection::open_in_memory().and_then(Self::init)
    }

    fn with<T>(&self, f: impl FnOnce(&mut Connection) -> DbResult<T>) -> DbResult<T> {
        // A panic while holding the lock leaves the connection itself fine.
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut conn)
    }

    fn bump_epoch(conn: &Connection, previous: i64) -> DbResult<()> {
        Self::set_kv(conn, K_EPOCH, &(previous + 1).to_string())
    }

    // ── kv ──

    fn get_kv(conn: &Connection, key: &str) -> DbResult<Option<String>> {
        conn.query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0)).optional()
    }

    fn set_kv(conn: &Connection, key: &str, value: &str) -> DbResult<()> {
        conn.execute("INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [key, value])?;
        Ok(())
    }

    fn get_i64(conn: &Connection, key: &str) -> DbResult<i64> {
        Ok(Self::get_kv(conn, key)?.and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    pub fn markers(&self) -> DbResult<Markers> {
        self.with(|c| {
            Ok(Markers {
                window_after: Self::get_i64(c, K_WINDOW_AFTER)?,
                summary_upto: Self::get_i64(c, K_SUMMARY_UPTO)?,
                facts_upto: Self::get_i64(c, K_FACTS_UPTO)?,
            })
        })
    }

    /// See `K_EPOCH`.
    pub fn epoch(&self) -> DbResult<i64> {
        self.with(|c| Self::get_i64(c, K_EPOCH))
    }

    pub fn summary(&self) -> DbResult<String> {
        self.with(|c| Ok(Self::get_kv(c, K_SUMMARY)?.unwrap_or_default()))
    }

    pub fn last_pass_at(&self) -> DbResult<Option<i64>> {
        self.with(|c| Ok(Self::get_kv(c, K_LAST_PASS)?.and_then(|v| v.parse().ok())))
    }

    // ── messages ──

    /// Returns the message's id (the existing one if this uid was stored before).
    pub fn insert_message(&self, e: &HistoryEntry) -> DbResult<i64> {
        self.with(|c| {
            let n = c.execute(
                "INSERT OR IGNORE INTO messages (uid, role, content, partial, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![e.id, role_str(e.role), e.text, i64::from(e.partial), e.ts],
            )?;
            if n == 0 {
                return c.query_row("SELECT id FROM messages WHERE uid = ?1", [&e.id], |r| r.get(0));
            }
            Ok(c.last_insert_rowid())
        })
    }

    pub fn delete_message(&self, uid: &str) -> DbResult<()> {
        self.with(|c| {
            c.execute("DELETE FROM messages WHERE uid = ?1", [uid])?;
            Ok(())
        })
    }

    pub fn max_message_id(&self) -> DbResult<i64> {
        self.with(|c| c.query_row("SELECT COALESCE(MAX(id), 0) FROM messages", [], |r| r.get(0)))
    }

    pub fn message_count(&self) -> DbResult<i64> {
        self.with(|c| c.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0)))
    }

    /// The newest `limit` messages, oldest first.
    pub fn recent_messages(&self, limit: usize) -> DbResult<Vec<StoredMessage>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT id, uid, role, content, partial, created_at FROM (
                   SELECT * FROM messages ORDER BY id DESC LIMIT ?1
                 ) ORDER BY id ASC",
            )?;
            let rows = stmt.query_map([limit as i64], row_to_message)?;
            rows.collect()
        })
    }

    /// Messages with `after < id <= upto`, oldest first, at most `limit`.
    pub fn messages_between(&self, after: i64, upto: i64, limit: usize) -> DbResult<Vec<StoredMessage>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT id, uid, role, content, partial, created_at FROM messages
                 WHERE id > ?1 AND id <= ?2 ORDER BY id ASC LIMIT ?3",
            )?;
            let rows = stmt.query_map(params![after, upto, limit as i64], row_to_message)?;
            rows.collect()
        })
    }

    /// Moves the window: everything up to `window_after` is no longer sent word for word. Never moves back
    /// (only deleting the conversation resets it).
    pub fn set_window_after(&self, window_after: i64) -> DbResult<()> {
        self.with(|c| {
            let cur = Self::get_i64(c, K_WINDOW_AFTER)?;
            if window_after > cur {
                Self::set_kv(c, K_WINDOW_AFTER, &window_after.to_string())?;
            }
            Ok(())
        })
    }

    /// Deletes the conversation (messages, summary, markers). Facts stay.
    pub fn clear_conversation(&self) -> DbResult<()> {
        self.with(|c| {
            let tx = c.transaction()?;
            let epoch = Self::get_i64(&tx, K_EPOCH)?;
            tx.execute("DELETE FROM messages", [])?;
            tx.execute("DELETE FROM kv WHERE key IN (?1, ?2, ?3, ?4)", [K_WINDOW_AFTER, K_SUMMARY_UPTO, K_FACTS_UPTO, K_SUMMARY])?;
            Self::bump_epoch(&tx, epoch)?;
            tx.commit()
        })
    }

    /// Deletes everything: conversation, facts, summary.
    pub fn clear_all(&self) -> DbResult<()> {
        self.with(|c| {
            let tx = c.transaction()?;
            let epoch = Self::get_i64(&tx, K_EPOCH)?;
            tx.execute("DELETE FROM messages", [])?;
            tx.execute("DELETE FROM facts", [])?;
            tx.execute("DELETE FROM kv", [])?;
            Self::bump_epoch(&tx, epoch)?;
            tx.commit()
        })?;
        // Give the space back (best effort).
        let _ = self.with(|c| c.execute_batch("VACUUM"));
        Ok(())
    }

    // ── facts ──

    pub fn facts(&self) -> DbResult<Vec<Fact>> {
        self.with(|c| {
            let mut stmt = c.prepare("SELECT id, content, category, importance, source, created_at, updated_at FROM facts ORDER BY id ASC")?;
            let rows = stmt.query_map([], row_to_fact)?;
            rows.collect()
        })
    }

    pub fn add_fact(&self, text: &str, category: Category, importance: u8, source: FactSource, now: i64) -> DbResult<Fact> {
        self.with(|c| {
            c.execute(
                "INSERT INTO facts (content, category, importance, source, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![text, category.as_str(), i64::from(importance), source.as_str(), now],
            )?;
            let id = c.last_insert_rowid();
            Ok(Fact { id, text: text.to_string(), category, importance, source, created_at: now, updated_at: now })
        })
    }

    /// Returns false if there is no such fact.
    pub fn update_fact(&self, id: i64, text: &str, category: Category, importance: u8, source: FactSource, now: i64) -> DbResult<bool> {
        self.with(|c| {
            let n = c.execute(
                "UPDATE facts SET content = ?2, category = ?3, importance = ?4, source = ?5, updated_at = ?6 WHERE id = ?1",
                params![id, text, category.as_str(), i64::from(importance), source.as_str(), now],
            )?;
            Ok(n > 0)
        })
    }

    pub fn delete_fact(&self, id: i64) -> DbResult<bool> {
        self.with(|c| Ok(c.execute("DELETE FROM facts WHERE id = ?1", [id])? > 0))
    }

    /// Stores the result of a memory pass in one transaction: new and updated facts, the summary (when
    /// messages were folded into it) and the markers. `None` = the conversation was deleted since the pass
    /// started (nothing written).
    pub fn apply_pass(&self, commit: &PassCommit) -> DbResult<Option<Vec<Fact>>> {
        self.with(|c| {
            let tx = c.transaction()?;
            if Self::get_i64(&tx, K_EPOCH)? != commit.epoch {
                return Ok(None);
            }
            let mut learned = Vec::new();
            for (id, f) in &commit.updates {
                let n = tx.execute(
                    "UPDATE facts SET content = ?2, category = ?3, importance = ?4, updated_at = ?5 WHERE id = ?1",
                    params![id, f.text, f.category.as_str(), i64::from(f.importance), commit.now],
                )?;
                if n > 0 {
                    learned.push(Fact { id: *id, text: f.text.clone(), category: f.category, importance: f.importance, source: FactSource::Pass, created_at: commit.now, updated_at: commit.now });
                }
            }
            for f in &commit.inserts {
                tx.execute(
                    "INSERT INTO facts (content, category, importance, source, created_at, updated_at) VALUES (?1, ?2, ?3, 'pass', ?4, ?4)",
                    params![f.text, f.category.as_str(), i64::from(f.importance), commit.now],
                )?;
                let id = tx.last_insert_rowid();
                learned.push(Fact { id, text: f.text.clone(), category: f.category, importance: f.importance, source: FactSource::Pass, created_at: commit.now, updated_at: commit.now });
            }
            if let Some(summary) = &commit.summary {
                Self::set_kv(&tx, K_SUMMARY, summary)?;
            }
            if let Some(upto) = commit.summary_upto {
                let cur = Self::get_i64(&tx, K_SUMMARY_UPTO)?;
                Self::set_kv(&tx, K_SUMMARY_UPTO, &upto.max(cur).to_string())?;
            }
            if let Some(upto) = commit.facts_upto {
                let cur = Self::get_i64(&tx, K_FACTS_UPTO)?;
                Self::set_kv(&tx, K_FACTS_UPTO, &upto.max(cur).to_string())?;
            }
            if let Some(after) = commit.window_after {
                let cur = Self::get_i64(&tx, K_WINDOW_AFTER)?;
                Self::set_kv(&tx, K_WINDOW_AFTER, &after.max(cur).to_string())?;
            }
            Self::set_kv(&tx, K_LAST_PASS, &commit.now.to_string())?;
            tx.commit()?;
            Ok(Some(learned))
        })
    }
}

// ── reminders ──

impl Store {
    pub fn add_reminder(&self, text: &str, due_at: i64, now: i64) -> DbResult<Reminder> {
        self.with(|c| {
            c.execute("INSERT INTO reminders (text, due_at, created_at) VALUES (?1, ?2, ?3)", params![text, due_at, now])?;
            Ok(Reminder { id: c.last_insert_rowid(), text: text.to_string(), due_at, created_at: now })
        })
    }

    /// Pending reminders, soonest first.
    pub fn pending_reminders(&self, limit: usize) -> DbResult<Vec<Reminder>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT id, text, due_at, created_at FROM reminders WHERE status = 'pending' ORDER BY due_at ASC, id ASC LIMIT ?1",
            )?;
            let rows = stmt.query_map([limit as i64], row_to_reminder)?;
            rows.collect()
        })
    }

    /// When the next pending reminder is due.
    pub fn next_reminder_due(&self) -> DbResult<Option<i64>> {
        self.with(|c| c.query_row("SELECT MIN(due_at) FROM reminders WHERE status = 'pending'", [], |r| r.get::<_, Option<i64>>(0)))
    }

    /// The pending reminders due by `now`, marked as fired in the same transaction (so each fires once).
    pub fn take_due_reminders(&self, now: i64) -> DbResult<Vec<Reminder>> {
        self.with(|c| {
            let tx = c.transaction()?;
            let due: Vec<Reminder> = {
                let mut stmt = tx.prepare(
                    "SELECT id, text, due_at, created_at FROM reminders WHERE status = 'pending' AND due_at <= ?1 ORDER BY due_at ASC, id ASC",
                )?;
                let rows = stmt.query_map([now], row_to_reminder)?;
                rows.collect::<DbResult<Vec<_>>>()?
            };
            tx.execute("UPDATE reminders SET status = 'fired', fired_at = ?1 WHERE status = 'pending' AND due_at <= ?1", [now])?;
            tx.commit()?;
            Ok(due)
        })
    }

    /// Cancels a pending reminder; `None` if there is no pending reminder with this id.
    pub fn cancel_reminder(&self, id: i64) -> DbResult<Option<Reminder>> {
        self.with(|c| {
            let found = c
                .query_row("SELECT id, text, due_at, created_at FROM reminders WHERE id = ?1 AND status = 'pending'", [id], row_to_reminder)
                .optional()?;
            if found.is_some() {
                c.execute("UPDATE reminders SET status = 'cancelled' WHERE id = ?1", [id])?;
            }
            Ok(found)
        })
    }
}

/// A new or changed fact proposed by a memory pass (already cleaned, see `facts::merge`).
#[derive(Debug, Clone, PartialEq)]
pub struct FactDraft {
    pub text: String,
    pub category: Category,
    pub importance: u8,
}

/// Everything one memory pass writes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PassCommit {
    /// `Store::epoch()` when the pass started.
    pub epoch: i64,
    pub now: i64,
    pub inserts: Vec<FactDraft>,
    pub updates: Vec<(i64, FactDraft)>,
    pub summary: Option<String>,
    pub summary_upto: Option<i64>,
    pub facts_upto: Option<i64>,
    pub window_after: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(uid: &str, role: Role, text: &str, ts: i64) -> HistoryEntry {
        HistoryEntry { id: uid.into(), role, text: text.into(), ts, partial: false }
    }

    #[test]
    fn messages_round_trip_in_order() {
        let s = Store::open_in_memory().unwrap();
        let a = s.insert_message(&entry("u1", Role::User, "سلام", 1)).unwrap();
        let b = s.insert_message(&HistoryEntry { partial: true, ..entry("a1", Role::Assistant, "[[emo:smile]] Hi", 2) }).unwrap();
        assert!(b > a);
        assert_eq!(s.message_count().unwrap(), 2);
        let all = s.recent_messages(10).unwrap();
        assert_eq!(all.iter().map(|m| m.entry.id.as_str()).collect::<Vec<_>>(), ["u1", "a1"]);
        assert!(all[1].entry.partial && all[1].entry.role == Role::Assistant);
        assert_eq!(s.recent_messages(1).unwrap()[0].entry.id, "a1", "the newest ones");
        assert_eq!(s.insert_message(&entry("a1", Role::Assistant, "again", 3)).unwrap(), b, "same uid: same row");
        s.delete_message("a1").unwrap();
        assert_eq!(s.max_message_id().unwrap(), a);
        assert_eq!(s.messages_between(0, a, 10).unwrap().len(), 1);
        assert_eq!(s.messages_between(a, 99, 10).unwrap().len(), 0);
        // ids are never reused
        let c = s.insert_message(&entry("u2", Role::User, "again", 4)).unwrap();
        assert!(c > b);
    }

    #[test]
    fn a_pass_commit_is_applied_at_once_and_markers_never_go_back() {
        let s = Store::open_in_memory().unwrap();
        let f = s.add_fact("Sara has a cat.", Category::Identity, 3, FactSource::Pass, 10).unwrap();
        let commit = PassCommit {
            now: 20,
            inserts: vec![FactDraft { text: "Sara likes jazz.".into(), category: Category::Preference, importance: 2 }],
            updates: vec![(f.id, FactDraft { text: "Sara has two cats.".into(), category: Category::Identity, importance: 3 })],
            summary: Some("They talked about cats.".into()),
            summary_upto: Some(5),
            facts_upto: Some(7),
            window_after: Some(5),
            epoch: 0,
        };
        let learned = s.apply_pass(&commit).unwrap().unwrap();
        assert_eq!(learned.len(), 2);
        let facts = s.facts().unwrap();
        assert_eq!(facts.iter().map(|f| f.text.as_str()).collect::<Vec<_>>(), ["Sara has two cats.", "Sara likes jazz."]);
        assert_eq!(s.summary().unwrap(), "They talked about cats.");
        assert_eq!(s.markers().unwrap(), Markers { window_after: 5, summary_upto: 5, facts_upto: 7 });
        assert_eq!(s.last_pass_at().unwrap(), Some(20));
        s.apply_pass(&PassCommit { now: 30, facts_upto: Some(3), ..PassCommit::default() }).unwrap();
        assert_eq!(s.markers().unwrap().facts_upto, 7);
        assert_eq!(s.summary().unwrap(), "They talked about cats.", "no summary in the commit: kept");
        // a pass that started before the conversation was deleted writes nothing
        s.clear_conversation().unwrap();
        assert_eq!(s.epoch().unwrap(), 1);
        let stale = PassCommit { now: 40, summary: Some("old".into()), window_after: Some(9), ..PassCommit::default() };
        assert_eq!(s.apply_pass(&stale).unwrap(), None);
        assert_eq!(s.markers().unwrap(), Markers::default());
    }

    #[test]
    fn clearing_the_conversation_keeps_facts_and_clear_all_does_not() {
        let s = Store::open_in_memory().unwrap();
        s.insert_message(&entry("u1", Role::User, "hi", 1)).unwrap();
        s.add_fact("Sara is 30.", Category::Identity, 4, FactSource::User, 1).unwrap();
        s.apply_pass(&PassCommit { now: 2, summary: Some("x".into()), summary_upto: Some(1), facts_upto: Some(1), window_after: Some(1), ..PassCommit::default() }).unwrap();
        s.clear_conversation().unwrap();
        assert_eq!(s.message_count().unwrap(), 0);
        assert_eq!(s.markers().unwrap(), Markers::default());
        assert_eq!(s.summary().unwrap(), "");
        assert_eq!(s.facts().unwrap().len(), 1);
        s.clear_all().unwrap();
        assert!(s.facts().unwrap().is_empty());
        assert_eq!(s.epoch().unwrap(), 2, "epoch survives clear_all");
    }

    #[test]
    fn facts_can_be_edited_and_deleted() {
        let s = Store::open_in_memory().unwrap();
        let f = s.add_fact("Likes tea.", Category::Preference, 2, FactSource::User, 1).unwrap();
        assert!(s.update_fact(f.id, "Likes green tea.", Category::Preference, 3, FactSource::User, 2).unwrap());
        assert!(!s.update_fact(999, "x", Category::Other, 1, FactSource::User, 2).unwrap());
        let got = &s.facts().unwrap()[0];
        assert_eq!((got.text.as_str(), got.importance, got.updated_at, got.source), ("Likes green tea.", 3, 2, FactSource::User));
        assert!(s.delete_fact(f.id).unwrap());
        assert!(!s.delete_fact(f.id).unwrap());
    }

    #[test]
    fn reminders_fire_once_in_order_and_can_be_cancelled() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.next_reminder_due().unwrap(), None);
        let tea = s.add_reminder("چای", 2_000, 1).unwrap();
        let call = s.add_reminder("Call mom", 1_000, 1).unwrap();
        let later = s.add_reminder("Later", 9_000, 1).unwrap();
        assert_eq!(s.pending_reminders(10).unwrap().iter().map(|r| r.id).collect::<Vec<_>>(), [call.id, tea.id, later.id]);
        assert_eq!(s.next_reminder_due().unwrap(), Some(1_000));
        assert_eq!(s.cancel_reminder(later.id).unwrap().map(|r| r.text), Some("Later".to_string()));
        assert_eq!(s.cancel_reminder(later.id).unwrap(), None, "only pending ones");
        let due = s.take_due_reminders(2_500).unwrap();
        assert_eq!(due.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["Call mom", "چای"]);
        assert!(s.take_due_reminders(2_500).unwrap().is_empty(), "fired once");
        assert_eq!(s.next_reminder_due().unwrap(), None);
        assert_eq!(s.cancel_reminder(tea.id).unwrap(), None, "already fired");
        // reminders are not memory
        s.add_reminder("x", 5_000, 1).unwrap();
        s.clear_all().unwrap();
        assert_eq!(s.pending_reminders(10).unwrap().len(), 1);
    }

    #[test]
    fn a_file_database_survives_reopening() {
        let dir = std::env::temp_dir().join(format!("aura-store-test-{}", std::process::id()));
        let path = dir.join("aura.db");
        let _ = fs::remove_dir_all(&dir);
        {
            let s = Store::open(&path).unwrap();
            s.insert_message(&entry("u1", Role::User, "remember me", 1)).unwrap();
            s.set_window_after(1).unwrap();
            s.set_window_after(0).unwrap(); // never back
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.recent_messages(5).unwrap()[0].entry.text, "remember me");
        assert_eq!(s.markers().unwrap().window_after, 1);
        drop(s);
        let _ = fs::remove_dir_all(&dir);
    }
}
