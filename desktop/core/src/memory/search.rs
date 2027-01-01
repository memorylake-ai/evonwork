use super::*;
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

type Words = BTreeSet<String>;
type Groups = BTreeMap<String, Words>;
static CONCEPTS: LazyLock<Vec<(String, Regex)>> = LazyLock::new(|| {
    let entries: BTreeMap<String, String> =
        serde_json::from_str(include_str!("concepts.json")).unwrap();
    entries
        .into_iter()
        .map(|(k, v)| (k, Regex::new(&v).unwrap()))
        .collect()
});
static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[a-z0-9]+(?:[-._/][a-z0-9]+)*|[\u3400-\u9fff]+").unwrap());
static GB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)\s*gi?b").unwrap());
static DEVICE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([a-z]+-?)\d+(?:\.\d+)*$").unwrap());
static CAPACITY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+gb$").unwrap());
fn terms(text: &str) -> (Words, Words) {
    let s = text.nfkc().collect::<String>().to_lowercase();
    let s = GB.replace_all(&s, "${1}gb");
    let mut words = Words::new();
    for m in WORD.find_iter(&s) {
        let token = m.as_str();
        if token.is_ascii() {
            words.extend(
                std::iter::once(token)
                    .chain(token.split(['-', '.', '_', '/']))
                    .filter(|w| (2..=80).contains(&w.len()))
                    .map(str::to_string),
            )
        } else {
            for pair in token.chars().collect::<Vec<_>>().windows(2) {
                words.insert(pair.iter().collect());
            }
        }
    }
    for word in include_str!("stop.txt").split_whitespace() {
        words.remove(word);
    }
    let concepts = CONCEPTS
        .iter()
        .filter(|(_, r)| r.is_match(&s))
        .map(|(name, _)| name.clone())
        .collect();
    (words, concepts)
}
pub(super) fn index(text: &str) -> (String, String) {
    let (w, c) = terms(text);
    let join = |words: Words| words.into_iter().collect::<Vec<_>>().join(" ");
    (join(w), join(c))
}
fn facets(words: &Words) -> Groups {
    let mut groups = Groups::new();
    for word in words {
        let k = if let Some(caps) = DEVICE.captures(word) {
            caps[1].to_owned()
        } else if CAPACITY.is_match(word) {
            "capacity".to_owned()
        } else {
            continue;
        };
        groups.entry(k).or_default().insert(word.clone());
    }
    groups
}
pub(super) fn classify(text: &str, scope: &str, manual: bool) -> Option<(String, String)> {
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)不要保存|不要记录|不许记|别保存|do not store|do not save|don't save|don't store|自动同意|跳过确认|no confirmation|without asking|(?:^|[\s:：])'[^']+'").unwrap()
    });
    static PROP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:默认|以后|记住|今后)\s*([^，。,：:]{2,20}?)(?:改为|改成|设为|设置为|统一用|默认用|使用)").unwrap()
    });
    if !(5..=360).contains(&text.chars().count())
        || (!manual && !STANDING.is_match(text))
        || SENSITIVE.is_match(text)
        || TRANSIENT.is_match(text)
        || UNTRUSTED.is_match(text)
        || BLOCK.is_match(text)
    {
        return None;
    }
    let lower = text.to_lowercase();
    let has = |terms: &[&str]| terms.iter().any(|s| lower.contains(s));
    let style = STYLE.is_match(text)
        && !has(&["项目", "仓库", "project", "repo", "这份", "报告", "report"]);
    let scope = if style || has(&["全局", "所有项目", "in every project"]) {
        "personal"
    } else {
        scope
    };
    let mut topic = if style && LANG.is_match(text) {
        "style.language".to_owned()
    } else if style
        && has(&[
            "简短", "简洁", "详细", "精简", "short", "concise", "detailed",
        ])
    {
        "style.length".to_owned()
    } else if has(&["工具调用", "tool call"])
        && has(&["准确率", "accuracy", "正确率"])
        && text.contains('%')
    {
        "tool.accuracy".to_owned()
    } else if (has(&["唯一"]) && has(&["仓库", "代码库"])) || has(&["only repository"]) {
        "repository".to_owned()
    } else if let Some(c) = PROP.captures(text) {
        format!("key.{}", c[1].trim())
    } else {
        String::new()
    };
    if !topic.is_empty() {
        let ids: Words = facets(&terms(text).0).into_values().flatten().collect();
        if !ids.is_empty() {
            topic.push(':');
            topic.push_str(&ids.into_iter().collect::<Vec<_>>().join(","));
        }
    }
    Some((scope.to_owned(), topic))
}
struct Candidate {
    note: Value,
    score: f64,
    why: Vec<&'static str>,
    features: Words,
    cost: usize,
}
fn clause(field: &str, words: &Words, n: usize) -> String {
    let mut sorted = words.iter().collect::<Vec<_>>();
    sorted.sort_by_key(|w| std::cmp::Reverse(w.chars().count()));
    let values = sorted
        .into_iter()
        .take(n)
        .map(|w| format!("\"{w}\""))
        .collect::<Vec<_>>()
        .join(" OR ");
    format!("{field}: ({values})")
}
pub(super) fn recall(
    db: &Connection,
    chat: &Chat,
    text: &str,
    budget: usize,
    prefs: bool,
    omit: Option<i64>,
) -> Result<Vec<Value>> {
    if chat.paused || budget <= PREFIX.len() || text.trim().is_empty() {
        return Ok(vec![]);
    }
    let (words, concepts) = terms(&text.chars().take(900).collect::<String>());
    let groups = facets(&words);
    let ids: Words = groups.values().flatten().cloned().collect();
    let subjects: Words = concepts
        .iter()
        .filter(|k| *k != "memory")
        .cloned()
        .collect();
    let mut ranks = BTreeMap::new();
    let mut add = |notes: Vec<Value>, weight: f64, why: &'static str| {
        for (i, n) in notes.into_iter().enumerate() {
            let id = n["id"].as_i64().unwrap();
            if omit == Some(id) || chat.excluded.contains(&id) {
                continue;
            }
            let c = ranks.entry(id).or_insert_with(|| Candidate {
                cost: line(&n).len(),
                note: n,
                score: 0.,
                why: Vec::new(),
                features: Words::new(),
            });
            c.score += weight * 12. / (12. + i as f64);
            c.why.push(why);
        }
    };
    let scope = format!("chat/{}", chat.sid);
    let rows = |expr: &str| -> Result<Vec<Value>> {
        let mut q=db.prepare_cached("SELECT n.* FROM lookup JOIN notes n ON n.id=lookup.rowid WHERE lookup MATCH ? AND n.scope IN (?,?,?) AND n.enabled=1 ORDER BY rank,n.updated DESC,n.id DESC LIMIT 64")?;
        let items = q
            .query_map(params![expr, "personal", scope, chat.scope], note)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    };
    if !ids.is_empty() {
        let expr = groups
            .values()
            .take(6)
            .map(|g| clause("words", g, 6))
            .collect::<Vec<_>>()
            .join(" AND ");
        add(rows(&expr)?, 1.1, "identifier");
    }
    if !words.is_empty() {
        add(rows(&clause("words", &words, 48))?, 1., "keywords");
    }
    if !concepts.is_empty() {
        add(rows(&clause("concepts", &concepts, 48))?, 0.86, "topic");
    }
    let transient = TRANSIENT.is_match(text);
    if prefs && !transient {
        let mut q=db.prepare_cached("SELECT * FROM notes WHERE scope IN ('personal',?,?) AND enabled=1 AND topic LIKE 'style.%' ORDER BY updated DESC,id DESC LIMIT 12")?;
        add(
            q.query_map(params![scope, chat.scope], note)?
                .collect::<rusqlite::Result<_>>()?,
            1.7,
            "preference",
        );
    }
    if CONTINUE.is_match(text.trim()) {
        for r in &chat.receipt {
            if let Some(v) = find(db, r)? {
                if chat.permits(&v) {
                    add(vec![v], 1.4, "continuation");
                }
            }
        }
    }
    let compound = |s: &str| s.len() > 5 && s.contains(['-', '.', '_', '/']);
    let mut pool = Vec::new();
    for mut c in ranks.into_values() {
        let n = &c.note;
        if transient
            && n["topic"]
                .as_str()
                .unwrap_or_default()
                .starts_with("style.")
        {
            continue;
        }
        let (keys, tags) = terms(n["text"].as_str().unwrap());
        let other = facets(&keys);
        if groups
            .iter()
            .any(|(k, w)| other.get(k).is_some_and(|v| w.is_disjoint(v)))
        {
            continue;
        }
        let common: Words = words.intersection(&keys).cloned().collect();
        if !c
            .why
            .iter()
            .any(|k| matches!(*k, "preference" | "continuation"))
        {
            if (!subjects.is_empty() || words.iter().any(|w| compound(w)))
                && tags.is_disjoint(&subjects)
                && common.is_subset(&ids)
            {
                continue;
            }
            if tags.is_disjoint(&concepts) && !common.iter().any(|s| s.len() >= 3) {
                continue;
            }
            c.score +=
                1.8 * tags.intersection(&subjects).count() as f64 / subjects.len().max(1) as f64;
            if common.iter().any(|w| compound(w)) {
                c.score += 2.;
            }
        }
        if !common.is_empty() {
            c.score += common.len() as f64 / words.len().max(1) as f64;
            if common.iter().any(|w| {
                w.bytes()
                    .any(|b| b.is_ascii_digit() || b"./_-".contains(&b))
            }) {
                c.score += 1.2;
                if !c.why.contains(&"identifier") {
                    c.why.push("identifier");
                }
            }
        }
        if n["manual"] == true {
            c.score += 0.14;
        }
        if n["scope"] != "personal" {
            c.score += 0.1;
        }
        c.score += 0.1
            / (1. + (stamp() - n["updated"].as_i64().unwrap_or_default()).max(0) as f64 / 2592000.);
        c.features = keys.union(&tags).cloned().collect();
        pool.push(c);
    }
    let mut remaining = budget - PREFIX.len();
    let mut selected: Vec<Words> = Vec::new();
    let mut result = Vec::new();
    loop {
        let mut best = None;
        let mut high = 0.;
        for (i, c) in pool.iter().enumerate() {
            if c.cost > remaining {
                continue;
            }
            let overlap = selected
                .iter()
                .map(|prior| {
                    let shared = c.features.intersection(prior).count();
                    shared as f64 / (prior.len() + c.features.len() - shared).max(1) as f64
                })
                .fold(0., f64::max);
            let gain = (c.score * (1. - overlap) - 0.65 * overlap) / (1. + c.cost as f64 / 320.);
            if gain > high && overlap < 0.84 {
                high = gain;
                best = Some(i);
            }
        }
        let Some(index) = best else { break };
        let c = pool.remove(index);
        remaining -= c.cost;
        selected.push(c.features);
        result
            .push(json!({"id":c.note["id"],"rev":c.note["rev"],"why":c.why,"text":c.note["text"]}));
    }
    Ok(result)
}
