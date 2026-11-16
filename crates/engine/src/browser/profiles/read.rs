//! A SQLite read transaction includes its live WAL without creating a temporary cookie copy.

use rusqlite::{Connection, OpenFlags, Row};
use serde::Serialize;

use super::{
    ImportError, ImportReport,
    crypt::Keys,
    discover::{Kind, Source},
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Cookie {
    name: String,
    value: String,
    url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    domain: Option<String>,
    path: String,
    secure: bool,
    http_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    same_site: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires: Option<f64>,
}

pub(super) struct Loaded {
    pub cookies: Vec<Cookie>,
    pub report: ImportReport,
}

pub(super) fn load(source: &Source) -> Result<Loaded, ImportError> {
    let keys = match source.kind {
        Kind::Chromium => Some(Keys::load(source)),
        Kind::Firefox => None,
    };
    load_with(source, keys.as_ref())
}

pub(super) fn load_with(source: &Source, keys: Option<&Keys>) -> Result<Loaded, ImportError> {
    let mut connection = Connection::open_with_flags(
        &source.database,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| ImportError::Read)?;
    connection
        .busy_timeout(std::time::Duration::ZERO)
        .map_err(|_| ImportError::Read)?;
    let transaction = connection.transaction().map_err(|_| ImportError::Read)?;
    // Values live only until CDP imports them. No decrypted database or source path is persisted.
    let mut loaded = Loaded {
        cookies: Vec::new(),
        report: ImportReport::default(),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| ImportError::Read)?
        .as_secs_f64();
    match source.kind {
        Kind::Chromium => chromium(&transaction, keys, now, &mut loaded),
        Kind::Firefox => firefox(&transaction, now, &mut loaded),
    }
    .map_err(|_| ImportError::Read)?;
    Ok(loaded)
}

fn columns(connection: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    // Owned column names survive the schema statement; one small list for schema compatibility.
    let mut statement = connection.prepare(if table == "cookies" {
        "PRAGMA table_info(cookies)"
    } else {
        "PRAGMA table_info(moz_cookies)"
    })?;
    statement.query_map([], |row| row.get(1))?.collect()
}

fn chromium(
    connection: &Connection,
    keys: Option<&Keys>,
    now: f64,
    loaded: &mut Loaded,
) -> rusqlite::Result<()> {
    let version: u32 = connection.query_row(
        "SELECT CAST(value AS INTEGER) FROM meta WHERE key='version'",
        [],
        |row| row.get(0),
    )?;
    let columns = columns(connection, "cookies")?;
    let partitioned = columns.iter().any(|name| name == "top_frame_site_key");
    let same_site = columns.iter().any(|name| name == "samesite");
    // Schema-dependent SQL is constructed once, outside the per-cookie loop.
    let sql = format!(
        "SELECT host_key,name,value,encrypted_value,path,expires_utc,is_secure,is_httponly,{},{} FROM cookies",
        if same_site { "samesite" } else { "-1" },
        if partitioned {
            "top_frame_site_key"
        } else {
            "''"
        }
    );
    let mut statement = connection.prepare(&sql)?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let partition: String = row.get(9)?;
        if !partition.is_empty() {
            loaded.report.partitioned += 1;
            continue;
        }
        // Owned fields are moved into CDP parameters, surviving the next SQLite row.
        let host: String = row.get(0)?;
        let encrypted = row.get_ref(3)?.as_blob()?;
        let value = if encrypted.is_empty() {
            Some(row.get(2)?)
        } else if cfg!(windows) && !encrypted.starts_with(b"v") {
            #[cfg(windows)]
            {
                super::windows::unprotect(encrypted).and_then(|value| String::from_utf8(value).ok())
            }
            #[cfg(not(windows))]
            {
                None
            }
        } else {
            keys.and_then(|keys| keys.decrypt(encrypted, &host, version))
        };
        let Some(value) = value else {
            loaded.report.protected += 1;
            continue;
        };
        let expires: i64 = row.get(5)?;
        let expires = (expires > 0).then(|| expires as f64 / 1_000_000.0 - 11_644_473_600.0);
        let site: i64 = row.get(8)?;
        append(row, host, value, expires, site, now, loaded)?;
    }
    Ok(())
}

fn firefox(connection: &Connection, now: f64, loaded: &mut Loaded) -> rusqlite::Result<()> {
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let columns = columns(connection, "moz_cookies")?;
    let has = |column: &str| columns.iter().any(|name| name == column);
    // Older Firefox schemas can omit SameSite or the now-removed rawSameSite column.
    let sql = format!(
        "SELECT host,name,value,NULL,path,expiry,isSecure,isHttpOnly,{},{},{} FROM moz_cookies",
        if has("sameSite") { "sameSite" } else { "NULL" },
        if has("originAttributes") {
            "originAttributes"
        } else {
            "''"
        },
        if has("rawSameSite") {
            "rawSameSite"
        } else {
            "NULL"
        }
    );
    let mut statement = connection.prepare(&sql)?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let attributes: String = row.get(9)?;
        if !attributes.is_empty() {
            loaded.report.partitioned += 1;
            continue;
        }
        // Owned strings transfer from the row to its CDP cookie without copies.
        let host = row.get(0)?;
        let value = row.get(2)?;
        let expires: i64 = row.get(5)?;
        let expires =
            (expires > 0).then(|| expires as f64 / if version >= 16 { 1000.0 } else { 1.0 });
        let site: Option<i64> = row.get(8)?;
        let raw_site: Option<i64> = row.get(10)?;
        let site = match (site, raw_site) {
            (Some(1), Some(0)) | (None, _) => -1,
            (Some(site), _) => site,
        };
        append(row, host, value, expires, site, now, loaded)?;
    }
    Ok(())
}

fn append(
    row: &Row<'_>,
    host: String,
    value: String,
    expires: Option<f64>,
    site: i64,
    now: f64,
    loaded: &mut Loaded,
) -> rusqlite::Result<()> {
    if expires.is_some_and(|expiry| expiry <= now) {
        loaded.report.expired += 1;
        return Ok(());
    }
    // Database row fields move into the cookie; CDP owns them after the read transaction ends.
    let name: String = row.get(1)?;
    let path: String = row.get(4)?;
    let secure: bool = row.get(6)?;
    let http_only = row.get(7)?;
    let bare = host.trim_start_matches('.');
    if bare.is_empty()
        || bare
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '?' | '#' | '@' | ' '))
        || !path.starts_with('/')
    {
        loaded.report.rejected += 1;
        return Ok(());
    }
    // Host-only cookies must omit domain; supplying one would broaden their subdomain scope.
    let url = format!("{}://{bare}{path}", if secure { "https" } else { "http" });
    loaded.cookies.push(Cookie {
        name,
        value,
        url,
        domain: host.starts_with('.').then_some(host),
        path,
        secure,
        http_only,
        same_site: match site {
            0 => Some("None"),
            1 => Some("Lax"),
            2 => Some("Strict"),
            _ => None,
        },
        expires,
    });
    Ok(())
}
