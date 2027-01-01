use crate::*;
use rusqlite::{params, OptionalExtension};
use std::collections::HashSet;

macro_rules! fixture {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(
                "../../../src/evoninfer/data/datasets/",
                $name,
                ".json"
            )),
        )
    };
}
const FIXED: [(&str, &str); 4] = [
    fixture!("agent-tools"),
    fixture!("aider-python"),
    fixture!("gsm8k"),
    fixture!("long-iteration"),
];
fn builtin(id: &str) -> bool {
    FIXED.iter().any(|(k, _)| *k == id)
}
fn slug(v: &str) -> bool {
    (1..=64).contains(&v.len())
        && !v.starts_with('-')
        && v.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn string(v: &Value, max: usize) -> bool {
    v.as_str()
        .is_some_and(|s| !s.trim().is_empty() && s.chars().count() <= max)
}
fn decimal(s: &str) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    let mut pieces = s.split('.');
    let digits = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
    digits(pieces.next().unwrap()) && pieces.next().is_none_or(digits) && pieces.next().is_none()
}
fn validate(v: &Value) -> bool {
    if !v.as_object().is_some_and(|m| {
        m.keys().all(|k| {
            matches!(
                k.as_str(),
                "version" | "id" | "name" | "description" | "category" | "source" | "cases"
            )
        })
    }) || v["version"].as_u64() != Some(1)
        || !v["id"].as_str().is_some_and(|s| slug(s) && !builtin(s))
        || !string(&v["name"], 80)
        || !matches!(
            v["category"].as_str(),
            Some("math" | "agent" | "code" | "long" | "custom")
        )
        || !["description", "source"]
            .iter()
            .all(|k| v[*k].as_str().is_some_and(|s| s.chars().count() <= 512))
    {
        return false;
    }
    let Some(rows) = v["cases"].as_array() else {
        return false;
    };
    let mut ids = HashSet::new();
    (1..=100).contains(&rows.len())
        && rows.iter().all(|r| {
            r.as_object().is_some_and(|m| m.len() == 4)
                && r["id"].as_str().is_some_and(|s| slug(s) && ids.insert(s))
                && string(&r["prompt"], 8192)
                && string(&r["expected"], 512)
                && match r["kind"].as_str() {
                    Some("exact") => true,
                    Some("number") => decimal(r["expected"].as_str().unwrap()),
                    _ => false,
                }
        })
}
pub fn catalog(db: &Store) -> Result<Vec<Value>> {
    let mut data = FIXED
        .iter()
        .map(|(_, bytes)| serde_json::from_str(bytes))
        .collect::<serde_json::Result<Vec<Value>>>()?;
    data.extend(db.rows("SELECT body FROM datasets ORDER BY id LIMIT 100")?);
    for item in &mut data {
        let id = item["id"].as_str().context("Dataset ID")?;
        let fixed = builtin(id);
        let obj = item.as_object_mut().context("Dataset")?;
        let cases = obj.remove("cases").context("Missing cases")?;
        obj.insert(
            "count".into(),
            json!(cases.as_array().context("Invalid cases")?.len()),
        );
        obj.insert("builtin".into(), json!(fixed));
    }
    Ok(data)
}
pub fn add(db: &Store, mut v: Value) -> Reply {
    let m = v.as_object_mut().ok_or_else(|| bad("Invalid dataset"))?;
    for (k, val) in [
        ("category", "custom"),
        ("description", ""),
        ("source", "Local import"),
    ] {
        m.entry(k).or_insert(json!(val));
    }
    if !validate(&v) {
        return Err(bad(
            "Invalid dataset, duplicate case or unsupported case type",
        ));
    }
    let n =
        db.0.execute(
            "INSERT OR IGNORE INTO datasets SELECT ?,? WHERE (SELECT COUNT(*) FROM datasets)<100",
            params![v["id"].as_str().unwrap(), v.to_string()],
        )
        .map_err(anyhow::Error::from)?;
    if n == 0 {
        return Err(Fault(
            StatusCode::CONFLICT,
            "Duplicate dataset or dataset limit reached",
        ));
    }
    ok(json!({"id":v["id"]}))
}
pub fn item(db: &Store, key: &str, delete: bool) -> Reply {
    let missing = || Fault(StatusCode::NOT_FOUND, "Dataset not found");
    if !slug(key) {
        return Err(missing());
    }
    if let Some((_, data)) = FIXED.iter().find(|(id, _)| *id == key) {
        if delete {
            return Err(Fault(
                StatusCode::FORBIDDEN,
                "Built-in datasets are read-only",
            ));
        }
        return ok(serde_json::from_str(data).map_err(anyhow::Error::from)?);
    }
    if delete {
        if db
            .0
            .execute("DELETE FROM datasets WHERE id=?", [key])
            .map_err(anyhow::Error::from)?
            != 1
        {
            return Err(missing());
        }
        return ok(json!({"removed":key}));
    }
    let s: String =
        db.0.query_row("SELECT body FROM datasets WHERE id=?", [key], |r| r.get(0))
            .optional()
            .map_err(anyhow::Error::from)?
            .ok_or_else(missing)?;
    ok(serde_json::from_str(&s).map_err(anyhow::Error::from)?)
}
