use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use rand_core::OsRng;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use crate::db::Db;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: i64,
    pub username: String,
    pub can_write: bool,
    pub enabled: bool,
    pub created_at: i64,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn list_accounts(db: &Db) -> rusqlite::Result<Vec<Account>> {
    db.with(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, username, can_write, enabled, created_at FROM accounts ORDER BY id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Account {
                id: row.get(0)?,
                username: row.get(1)?,
                can_write: row.get::<_, i64>(2)? != 0,
                enabled: row.get::<_, i64>(3)? != 0,
                created_at: row.get(4)?,
            })
        })?;
        rows.collect()
    })
}

pub fn save_account(
    db: &Db,
    id: Option<i64>,
    username: &str,
    password: Option<&str>,
    can_write: bool,
    enabled: bool,
) -> Result<Vec<Account>, String> {
    let username = username.trim();
    if username.is_empty() {
        return Err("用户名不能为空".into());
    }
    if username.contains(':') || username.chars().any(|c| c.is_control()) {
        return Err("用户名不能包含冒号或控制字符".into());
    }
    let password = password.filter(|p| !p.is_empty());

    let hash = match password {
        Some(pw) => {
            let salt = SaltString::generate(&mut OsRng);
            Argon2::default()
                .hash_password(pw.as_bytes(), &salt)
                .map_err(|e| format!("密码加密失败：{e}"))?
                .to_string()
        }
        None => String::new(),
    };

    match id {
        Some(id) => {
            let exists = db
                .with(|c| {
                    c.query_row("SELECT 1 FROM accounts WHERE id = ?1", [id], |_| Ok(()))
                        .optional()
                })
                .map_err(|e| e.to_string())?;
            if exists.is_none() {
                return Err("账号不存在".into());
            }
            if hash.is_empty() {
                db.with(|c| {
                    c.execute(
                        "UPDATE accounts SET username = ?1, can_write = ?2, enabled = ?3 WHERE id = ?4",
                        params![username, can_write as i64, enabled as i64, id],
                    )
                })
                .map_err(|e| duplicate_err(e))?;
            } else {
                db.with(|c| {
                    c.execute(
                        "UPDATE accounts SET username = ?1, password_hash = ?2, can_write = ?3, enabled = ?4 WHERE id = ?5",
                        params![username, hash, can_write as i64, enabled as i64, id],
                    )
                })
                .map_err(|e| duplicate_err(e))?;
            }
        }
        None => {
            if hash.is_empty() {
                return Err("新账号必须设置密码".into());
            }
            db.with(|c| {
                c.execute(
                    "INSERT INTO accounts(username, password_hash, can_write, enabled, created_at) VALUES (?1,?2,?3,?4,?5)",
                    params![username, hash, can_write as i64, enabled as i64, now_ms()],
                )
            })
            .map_err(|e| duplicate_err(e))?;
        }
    }
    list_accounts(db).map_err(|e| e.to_string())
}

fn duplicate_err(e: rusqlite::Error) -> String {
    match &e {
        rusqlite::Error::SqliteFailure(err, _) if err.code == rusqlite::ErrorCode::ConstraintViolation => {
            "用户名已存在".to_string()
        }
        _ => e.to_string(),
    }
}

pub fn delete_account(db: &Db, id: i64) -> Result<Vec<Account>, String> {
    db.with(|c| c.execute("DELETE FROM accounts WHERE id = ?1", [id]))
        .map_err(|e| e.to_string())?;
    list_accounts(db).map_err(|e| e.to_string())
}

/// Returns the account ID and whether it can write to WebDAV shares.
pub(crate) fn verify_account(db: &Db, username: &str, password: &str) -> Option<(i64, bool)> {
    let row: Option<(i64, String, i64, i64)> = db
        .with(|c| {
            c.query_row(
                "SELECT id, password_hash, can_write, enabled FROM accounts WHERE username = ?1",
                [username],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
        })
        .ok()
        .flatten();
    let (id, hash, can_write, enabled) = row?;
    if enabled == 0 {
        return None;
    }
    let parsed = PasswordHash::new(&hash).ok()?;
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .ok()?;
    Some((id, can_write != 0))
}

pub fn get_setting(db: &Db, key: &str) -> Option<String> {
    db.with(|c| {
        c.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get::<_, String>(0)
        })
        .optional()
    })
    .ok()
    .flatten()
}

pub fn set_setting(db: &Db, key: &str, value: &str) -> rusqlite::Result<()> {
    db.with(|c| {
        c.execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
    })?;
    Ok(())
}
