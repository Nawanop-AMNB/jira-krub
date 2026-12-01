use crate::application::ports::JiraGateway;
use crate::domain::{Issue, IssueKey};
use anyhow::Result;
use std::collections::HashSet;

pub const MIN_QUERY_CHARS: usize = 2;
pub const MAX_RESULTS: usize = 5;
/// Fetch more than shown so client-side ranking has something to rank: for a
/// key-shaped query these are the project's most recently updated issues, the
/// pool the "starts with" matches come from.
const FETCH: usize = 50;

/// What the typed query looks like.
#[derive(Debug, PartialEq, Eq)]
enum Shape {
    /// `KAN` — a project key prefix
    Project(String),
    /// `KAN-1` — a full or partial issue key
    Key { project: String, key: String },
    /// anything else — free text
    Text,
}

fn classify(q: &str) -> Shape {
    let up = q.trim().to_uppercase();
    let is_proj = |s: &str| {
        !s.is_empty()
            && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    match up.split_once('-') {
        Some((p, n)) if is_proj(p) && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => {
            Shape::Key { project: p.to_string(), key: up.clone() }
        }
        None if is_proj(&up) => Shape::Project(up),
        _ => Shape::Text,
    }
}

fn escape(q: &str) -> String {
    q.replace('\\', "\\\\").replace('"', "\\\"")
}

fn text_jql(q: &str) -> String {
    format!("text ~ \"{}*\" ORDER BY updated DESC", escape(q.trim()))
}

/// The search JQL. Jira's text search never matches keys, so a key-shaped
/// query lists the project instead, and the exact key is fetched on its own
/// (see `run`): `key = KAN-12` inside JQL would make the whole query fail
/// whenever that issue doesn't exist, e.g. while it is still being typed.
pub fn jql_for(query: &str) -> String {
    match classify(query) {
        Shape::Project(p) => format!("(project = {p} OR text ~ \"{}*\") ORDER BY updated DESC", escape(query.trim())),
        Shape::Key { project, .. } => format!("project = {project} ORDER BY updated DESC"),
        Shape::Text => text_jql(query),
    }
}

/// The number after the dash, for ordering `KAN-2` before `KAN-10`.
fn key_number(k: &str) -> u64 {
    k.rsplit_once('-').and_then(|(_, n)| n.parse().ok()).unwrap_or(u64::MAX)
}

/// Exact key first, then keys starting with the query in number order
/// (`KAN-1` → `KAN-1`, `KAN-10`, `KAN-11`, …, `KAN-100`), then the rest in
/// server order.
fn order(mut issues: Vec<Issue>, query: &str) -> Vec<Issue> {
    let up = query.trim().to_uppercase();
    issues.sort_by_key(|i| {
        let k = i.key.as_str();
        if k == up {
            (0, 0)
        } else if k.starts_with(&up) {
            (1, key_number(k))
        } else {
            (2, 0)
        }
    });
    issues
}

/// Truncation counts *groups*, not issues: a sub-task's group is its
/// parent's key, so several sub-task hits under one parent cost one slot, and
/// results beyond the `MAX_RESULTS`th group are dropped.
fn truncate_groups(mut issues: Vec<Issue>) -> Vec<Issue> {
    let group_key = |i: &Issue| i.parent.as_ref().map_or(i.key.as_str(), |p| p.key.as_str()).to_string();
    let mut seen: HashSet<String> = HashSet::new();
    issues.retain(|i| {
        let gk = group_key(i);
        if seen.contains(&gk) {
            return true;
        }
        if seen.len() >= MAX_RESULTS {
            return false;
        }
        seen.insert(gk);
        true
    });
    issues
}

pub fn run(gateway: &dyn JiraGateway, query: &str) -> Result<Vec<Issue>> {
    if query.trim().chars().count() < MIN_QUERY_CHARS {
        return Ok(Vec::new());
    }
    let shape = classify(query);
    let exact_key = match &shape {
        Shape::Key { key, .. } => IssueKey::parse(key).ok(),
        _ => None,
    };
    // The exact issue by key, in parallel with the search: found however old
    // it is, and a missing one (404) just means "no exact match".
    let (exact, found) = std::thread::scope(|s| {
        let exact = exact_key.as_ref().map(|k| s.spawn(move || gateway.get_issue(k).ok()));
        let found = gateway.search_issues(&jql_for(query), FETCH);
        (exact.and_then(|h| h.join().ok().flatten()), found)
    });
    let found = match found {
        Ok(v) => v,
        // `project = XYZ` on a project that doesn't exist (or isn't visible)
        // is a JQL error; the exact hit alone is then the answer, else fall
        // back to plain text search rather than failing the whole query.
        Err(_) if exact.is_some() => Vec::new(),
        Err(_) if shape != Shape::Text => gateway.search_issues(&text_jql(query), FETCH)?,
        Err(e) => return Err(e),
    };
    let mut issues = order(found, query);
    if let Some(hit) = exact {
        // First even when Jira answered with a moved issue's new key.
        issues.retain(|i| i.key != hit.key);
        issues.insert(0, hit);
    }
    Ok(truncate_groups(issues))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies() {
        assert_eq!(classify("kan"), Shape::Project("KAN".into()));
        assert_eq!(classify("KAN-1"), Shape::Key { project: "KAN".into(), key: "KAN-1".into() });
        assert_eq!(classify("sso outage"), Shape::Text);
        assert_eq!(classify("kan-"), Shape::Text);
        assert_eq!(classify("1kan"), Shape::Text);
    }

    #[test]
    fn builds_jql() {
        assert_eq!(jql_for("kan"), "(project = KAN OR text ~ \"kan*\") ORDER BY updated DESC");
        assert_eq!(jql_for("stw-123"), "project = STW ORDER BY updated DESC");
        assert_eq!(jql_for("supp"), "(project = SUPP OR text ~ \"supp*\") ORDER BY updated DESC");
        assert_eq!(jql_for("a \"b\""), "text ~ \"a \\\"b\\\"*\" ORDER BY updated DESC");
    }

    #[test]
    fn ranks_exact_then_prefix_in_number_order() {
        let mk = |k: &str| Issue::new(IssueKey::parse(k).unwrap(), "", "");
        let out = truncate_groups(order(vec![mk("KAN-104"), mk("KAN-12"), mk("KAN-1"), mk("KAN-2"), mk("KAN-10"), mk("KAN-4"), mk("KAN-5")], "kan-1"));
        let keys: Vec<&str> = out.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, vec!["KAN-1", "KAN-10", "KAN-12", "KAN-104", "KAN-2"]);
    }
}
