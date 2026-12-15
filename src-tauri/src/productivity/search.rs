use anyhow::{ensure, Result};
use rusqlite::types::Value;

pub fn clauses(query: &str) -> Result<(String, String, Vec<Value>)> {
    ensure!(query.len() <= 4096, "搜索条件过长");
    let mut sql = String::new();
    let mut params = vec![];
    let mut plain = vec![];
    // Quotes allow spaces in values; syntax stays separate from Everything.
    let mut tokens = vec![];
    let mut token = String::new();
    let mut quoted = false;
    for ch in query.chars() {
        if ch == '"' {
            quoted = !quoted;
        } else if ch.is_whitespace() && !quoted {
            if !token.is_empty() {
                tokens.push(std::mem::take(&mut token));
            }
        } else {
            token.push(ch);
        }
    }
    // Free text containing an unmatched quote must keep the legacy tolerant search.
    if !token.is_empty() {
        tokens.push(token);
    }
    for token in tokens {
        let (key, value) = token.split_once(':').unwrap_or(("", ""));
        match key {
            "app" => {
                sql.push_str(" AND COALESCE(source_app,'') LIKE ? ESCAPE '\\'");
                params.push(Value::Text(like(value)));
            }
            "tag" => {
                sql.push_str(" AND id IN (SELECT mt.item_id FROM item_tags mt JOIN tags t ON mt.tag_id=t.id WHERE t.name LIKE ? ESCAPE '\\')");
                params.push(Value::Text(like(value)));
            }
            "note" => {
                sql.push_str(
                    " AND id IN (SELECT item_id FROM item_metadata WHERE note LIKE ? ESCAPE '\\')",
                );
                params.push(Value::Text(like(value)));
            }
            "from" | "to" => {
                let date = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")?;
                let time = date
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_utc()
                    .timestamp_micros();
                sql.push_str(if key == "from" {
                    " AND created_at >= ?"
                } else {
                    " AND created_at < ?"
                });
                params.push(Value::Integer(
                    time + if key == "to" { 86_400_000_000 } else { 0 },
                ));
            }
            "re" => {
                ensure!(value.len() <= 256, "正则最长 256 字符");
                regex::RegexBuilder::new(value)
                    .size_limit(1_000_000)
                    .dfa_size_limit(1_000_000)
                    .build()?;
                sql.push_str(" AND bounded_regex(?, substr(preview,1,8192))");
                params.push(Value::Text(value.into()));
            }
            "py" => {
                sql.push_str(" AND pinyin_match(?, substr(preview,1,8192))");
                params.push(Value::Text(value.to_lowercase()));
            }
            "fuzzy" => {
                ensure!(value.chars().count() <= 64, "模糊词最长 64 字符");
                sql.push_str(" AND fuzzy_match(?, substr(preview,1,8192))");
                params.push(Value::Text(value.to_lowercase()));
            }
            _ => plain.push(token),
        }
    }
    Ok((plain.join(" "), sql, params))
}
fn like(value: &str) -> String {
    format!(
        "%{}%",
        value
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}
pub fn register(conn: &rusqlite::Connection) -> Result<()> {
    use rusqlite::functions::FunctionFlags;
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    let mut compiled: Option<(String, regex::Regex)> = None;
    conn.create_scalar_function("bounded_regex", 2, flags, move |ctx| {
        let pattern = ctx.get::<String>(0)?;
        let text = ctx.get::<String>(1)?;
        if compiled.as_ref().is_none_or(|(old, _)| old != &pattern) {
            let re = regex::RegexBuilder::new(&pattern)
                .size_limit(1_000_000)
                .dfa_size_limit(1_000_000)
                .build()
                .map_err(|e| rusqlite::Error::UserFunctionError(Box::new(e)))?;
            compiled = Some((pattern, re));
        }
        Ok(compiled.as_ref().unwrap().1.is_match(&text))
    })?;
    conn.create_scalar_function("pinyin_match", 2, flags, |ctx| {
        use pinyin::ToPinyin;
        let query = ctx.get::<String>(0)?;
        let text = ctx.get::<String>(1)?.to_lowercase();
        let mut full = String::new();
        let mut initials = String::new();
        for ch in text.chars() {
            if let Some(py) = ch.to_pinyin() {
                full.push_str(py.plain());
                initials.push(py.plain().chars().next().unwrap());
            } else {
                full.push(ch);
                initials.push(ch);
            }
        }
        Ok(full.contains(&query) || initials.contains(&query))
    })?;
    conn.create_scalar_function("fuzzy_match", 2, flags, |ctx| {
        let query = ctx.get::<String>(0)?;
        let text = ctx.get::<String>(1)?.to_lowercase();
        let mut chars = query.chars();
        let mut next = chars.next();
        for ch in text.chars() {
            if next == Some(ch) {
                next = chars.next();
            }
            if next.is_none() {
                break;
            }
        }
        Ok(next.is_none())
    })?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn syntax_is_parameterized_and_errors_are_visible() {
        let (plain, sql, values) =
            clauses("hello app:\"Office WPS\" tag:工作 note:100% from:2026-12-15").unwrap();
        assert_eq!(plain, "hello");
        assert!(!sql.contains("Office"));
        assert_eq!(values.len(), 4);
        assert!(clauses("re:[").is_err());
        assert!(clauses("from:bad").is_err());
    }
    #[test]
    fn chinese_pinyin_regex_and_fuzzy_work() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        register(&conn).unwrap();
        for (function, query, text) in [
            ("pinyin_match", "jtb", "剪贴板"),
            ("pinyin_match", "jiantie", "剪贴板"),
            ("bounded_regex", "^foo[0-9]+$", "foo42"),
            ("fuzzy_match", "scb", "super clipboard"),
        ] {
            let ok: bool = conn
                .query_row(&format!("SELECT {function}(?1,?2)"), [query, text], |r| {
                    r.get(0)
                })
                .unwrap();
            assert!(ok);
        }
    }
}
