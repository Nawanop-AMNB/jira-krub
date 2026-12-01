use crate::application::ports::{GatewayError, GatewayErrorKind, IssueWithWorklogs, JiraGateway, Me, NewWorklog, Window};
use crate::application::Credentials;
use crate::domain::{Deployment, Issue, IssueKey, ParentRef, RemoteWorklog, StatusCategory};
use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, Days, Local, NaiveDate, TimeZone};
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::{Value, json};
use std::time::Duration;

const STARTED_FMT: &str = "%Y-%m-%dT%H:%M:%S%.3f%z";

/// One client for both products. Cloud and Server / Data Center differ in:
/// REST version (3 vs 2), search paging (`nextPageToken` vs `startAt`), the
/// user id worklog authors are matched on (`accountId` vs `key`), comment
/// format (ADF vs plain text) and auth (email + API token vs PAT as Bearer,
/// or username + password).
pub struct HttpJiraGateway {
    http: Client,
    base: String,
    deployment: Deployment,
    username: String,
    token: String,
}

impl HttpJiraGateway {
    pub fn new(creds: &Credentials) -> Result<Self> {
        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("jira-krub/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            http,
            base: creds.site.as_str().to_string(),
            deployment: creds.deployment,
            username: creds.username.trim().to_string(),
            token: creds.api_token.clone(),
        })
    }

    fn url(&self, path: &str) -> String {
        let version = match self.deployment {
            Deployment::Cloud => 3,
            Deployment::Server => 2,
        };
        format!("{}/rest/api/{version}{}", self.base, path)
    }

    fn search_raw(&self, jql: &str, max: usize, fields: &str) -> Result<Vec<Value>> {
        match self.deployment {
            Deployment::Cloud => self.search_raw_cloud(jql, max, fields),
            Deployment::Server => self.search_raw_server(jql, max, fields),
        }
    }

    /// Server / DC: classic `/search`, paged by `startAt` against `total`.
    fn search_raw_server(&self, jql: &str, max: usize, fields: &str) -> Result<Vec<Value>> {
        let mut out: Vec<Value> = Vec::new();
        loop {
            let page = (max - out.len()).clamp(1, 100);
            let q = [("jql", jql.to_string()), ("fields", fields.to_string()), ("startAt", out.len().to_string()), ("maxResults", page.to_string())];
            let v = self.send(self.http.get(self.url("/search")).query(&q), "search")?;
            let issues = v["issues"].as_array().cloned().unwrap_or_default();
            let n = issues.len();
            out.extend(issues);
            let total = v["total"].as_u64().unwrap_or(0) as usize;
            if n == 0 || out.len() >= total || out.len() >= max {
                break;
            }
        }
        out.truncate(max);
        Ok(out)
    }

    /// Cloud: paged `/search/jql`, returning the raw issue objects.
    fn search_raw_cloud(&self, jql: &str, max: usize, fields: &str) -> Result<Vec<Value>> {
        let mut out: Vec<Value> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let page = (max - out.len()).clamp(1, 100);
            let mut q = vec![("jql", jql.to_string()), ("fields", fields.to_string()), ("maxResults", page.to_string())];
            if let Some(t) = &token {
                q.push(("nextPageToken", t.clone()));
            }
            let v = self.send(self.http.get(self.url("/search/jql")).query(&q), "search")?;
            out.extend(v["issues"].as_array().cloned().unwrap_or_default());
            match v["nextPageToken"].as_str() {
                Some(t) if v["isLast"].as_bool() != Some(true) && out.len() < max => token = Some(t.to_string()),
                _ => break,
            }
        }
        out.truncate(max);
        Ok(out)
    }

    fn send(&self, rb: RequestBuilder, what: &str) -> Result<Value> {
        let rb = match self.deployment {
            // Data Center PAT: the token alone identifies the user.
            Deployment::Server if self.username.is_empty() => rb.bearer_auth(&self.token),
            _ => rb.basic_auth(&self.username, Some(&self.token)),
        };
        let resp = rb
            .header("Accept", "application/json")
            .send()
            .map_err(|e| {
                let kind = if e.is_connect() || e.is_timeout() || e.is_request() {
                    GatewayErrorKind::Network
                } else {
                    GatewayErrorKind::Other
                };
                anyhow!(GatewayError { kind, message: format!("{what}: {e}") })
            })?;
        let status = resp.status();
        let text = resp.text().unwrap_or_default();
        if !status.is_success() {
            let kind = match status.as_u16() {
                401 | 403 => GatewayErrorKind::Unauthorized,
                404 => GatewayErrorKind::NotFound,
                _ => GatewayErrorKind::Other,
            };
            let detail = extract_error_message(&text).unwrap_or_else(|| text.chars().take(200).collect());
            return Err(anyhow!(GatewayError { kind, message: format!("{what}: HTTP {} {}", status.as_u16(), detail) }));
        }
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text).with_context(|| format!("{what}: bad JSON"))
    }
}

/// `[from 00:00, to 24:00)` in local time as epoch milliseconds.
fn window_millis(w: &Window) -> (i64, i64) {
    let start = Local.from_local_datetime(&w.from.and_hms_opt(0, 0, 0).unwrap()).single();
    let end = Local.from_local_datetime(&(w.to + Days::new(1)).and_hms_opt(0, 0, 0).unwrap()).single();
    (
        start.map(|d| d.timestamp_millis()).unwrap_or(0),
        end.map(|d| d.timestamp_millis() - 1).unwrap_or(i64::MAX),
    )
}

fn extract_error_message(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    if let Some(arr) = v["errorMessages"].as_array() {
        let msgs: Vec<&str> = arr.iter().filter_map(|m| m.as_str()).collect();
        if !msgs.is_empty() {
            return Some(msgs.join("; "));
        }
    }
    if let Some(obj) = v["errors"].as_object() {
        let msgs: Vec<String> = obj.iter().map(|(k, m)| format!("{k}: {}", m.as_str().unwrap_or(""))).collect();
        if !msgs.is_empty() {
            return Some(msgs.join("; "));
        }
    }
    None
}

/// Fields every issue lookup needs; the tasks tab sorts on `duedate`/`updated`,
/// colours by `status.statusCategory` (which Jira nests inside `status`), and
/// `parent`/`issuetype` tell a real sub-task from an issue that merely has an
/// Epic parent (R2/R4).
const ISSUE_FIELDS: &str = "summary,status,duedate,updated,parent,issuetype";
/// `ISSUE_FIELDS` plus a sub-task's own open/done children: `subtasks` can be
/// a large payload, so only the free-text ticket search and the assigned
/// sync search (which needs it to nest an unassigned sub-task under its
/// assigned parent) pay for it — the history search and single-issue
/// lookups don't.
const ISSUE_FIELDS_WITH_SUBTASKS: &str = "summary,status,duedate,updated,parent,issuetype,subtasks";

/// `fields.parent`, but only when `fields.issuetype.subtask` says this issue
/// really is a sub-task — a Story whose `parent` is an Epic must stay `None`.
fn parse_parent(fields: &Value) -> Option<ParentRef> {
    if fields["issuetype"]["subtask"].as_bool() != Some(true) {
        return None;
    }
    let parent = &fields["parent"];
    Some(ParentRef { key: IssueKey::parse(parent["key"].as_str()?).ok()?, summary: parent["fields"]["summary"].as_str().unwrap_or("").to_string() })
}

/// `fields.subtasks[]`: each child's own key/summary/status, with `parent`
/// pointing back at `v` so a nested child always knows its parent's summary.
/// A child with an unparseable key is skipped, not fatal.
fn parse_subtasks(v: &Value, parent_key: &IssueKey, parent_summary: &str) -> Vec<Issue> {
    v["fields"]["subtasks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let mut child = Issue::new(
                IssueKey::parse(s["key"].as_str()?).ok()?,
                s["fields"]["summary"].as_str().unwrap_or(""),
                s["fields"]["status"]["name"].as_str().unwrap_or(""),
            );
            child.status_category = status_category(&s["fields"]["status"]["statusCategory"]["key"]);
            child.parent = Some(ParentRef { key: parent_key.clone(), summary: parent_summary.to_string() });
            Some(child)
        })
        .collect()
}

fn status_category(v: &Value) -> StatusCategory {
    match v.as_str() {
        Some("indeterminate") => StatusCategory::Indeterminate,
        Some("done") => StatusCategory::Done,
        // "new", anything unrecognised, and a missing category all mean "not started".
        _ => StatusCategory::New,
    }
}

fn parse_issue(v: &Value) -> Option<Issue> {
    let fields = &v["fields"];
    let key = IssueKey::parse(v["key"].as_str()?).ok()?;
    let summary = fields["summary"].as_str().unwrap_or("");
    let mut issue = Issue::new(key.clone(), summary, fields["status"]["name"].as_str().unwrap_or(""));
    issue.status_category = status_category(&fields["status"]["statusCategory"]["key"]);
    issue.due = fields["duedate"].as_str().and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
    if let Some(updated) = fields["updated"].as_str().and_then(|s| DateTime::parse_from_str(s, STARTED_FMT).ok()) {
        issue.updated = updated.date_naive();
    }
    issue.parent = parse_parent(fields);
    issue.subtasks = parse_subtasks(v, &key, summary);
    Some(issue)
}

/// The id `myself` returns and worklog authors are matched on: Cloud's
/// `accountId`, Server / DC's user `key` (falling back to `name`, which
/// some old servers return without a key).
fn user_id(deployment: Deployment, user: &Value) -> Option<&str> {
    match deployment {
        Deployment::Cloud => user["accountId"].as_str(),
        Deployment::Server => user["key"].as_str().or_else(|| user["name"].as_str()),
    }
}

fn parse_worklog(key: &IssueKey, w: &Value) -> Option<RemoteWorklog> {
    let started = DateTime::parse_from_str(w["started"].as_str()?, STARTED_FMT).ok()?;
    Some(RemoteWorklog {
        id: w["id"].as_str().unwrap_or("").to_string(),
        issue_key: key.clone(),
        started,
        seconds: w["timeSpentSeconds"].as_u64().unwrap_or(0),
        // Server / DC send the comment as plain text, Cloud as ADF.
        comment: match w["comment"].as_str() {
            Some(text) => text.trim_end().to_string(),
            None => adf_text(&w["comment"]),
        },
    })
}

/// Flatten Atlassian Document Format to plain text, one line per paragraph
/// (hard breaks inside a paragraph become lines too).
fn adf_text(v: &Value) -> String {
    fn walk(v: &Value, out: &mut String) {
        if v["type"] == "hardBreak" {
            out.push('\n');
        }
        if let Some(t) = v["text"].as_str() {
            out.push_str(t);
        }
        if let Some(arr) = v["content"].as_array() {
            for (i, c) in arr.iter().enumerate() {
                if i > 0 && c["type"] == "paragraph" {
                    out.push('\n');
                }
                walk(c, out);
            }
        }
    }
    let mut s = String::new();
    walk(v, &mut s);
    s.trim_end().to_string()
}

fn adf_doc(paragraphs: &[String]) -> Value {
    json!({
        "type": "doc", "version": 1,
        "content": paragraphs.iter().map(|p| json!({
            "type": "paragraph",
            "content": [{ "type": "text", "text": p }]
        })).collect::<Vec<_>>()
    })
}

impl HttpJiraGateway {
    fn is_mine(&self, worklog: &Value, account_id: &str) -> bool {
        user_id(self.deployment, &worklog["author"]) == Some(account_id)
    }

    /// The `comment` body: ADF on Cloud, plain text (one line per
    /// paragraph) on Server / DC. An empty one clears a previous comment.
    fn comment_body(&self, paragraphs: &[String]) -> Value {
        match self.deployment {
            Deployment::Cloud => adf_doc(paragraphs),
            Deployment::Server => Value::String(paragraphs.join("\n")),
        }
    }
}

impl JiraGateway for HttpJiraGateway {
    fn myself(&self) -> Result<Me> {
        let v = self.send(self.http.get(self.url("/myself")), "myself")?;
        let what = match self.deployment {
            Deployment::Cloud => "myself: no accountId",
            Deployment::Server => "myself: no user key",
        };
        Ok(Me {
            account_id: user_id(self.deployment, &v).context(what)?.to_string(),
            display_name: v["displayName"].as_str().unwrap_or("").to_string(),
        })
    }

    fn search_issues(&self, jql: &str, max: usize) -> Result<Vec<Issue>> {
        Ok(self.search_raw(jql, max, ISSUE_FIELDS_WITH_SUBTASKS)?.iter().filter_map(parse_issue).collect())
    }

    fn search_issues_with_worklogs(&self, jql: &str, max: usize, account_id: &str, with_subtasks: bool) -> Result<Vec<IssueWithWorklogs>> {
        let base = if with_subtasks { ISSUE_FIELDS_WITH_SUBTASKS } else { ISSUE_FIELDS };
        let raw = self.search_raw(jql, max, &format!("{base},worklog"))?;
        Ok(raw
            .iter()
            .filter_map(|v| {
                let issue = parse_issue(v)?;
                let field = &v["fields"]["worklog"];
                let my_worklogs = field["worklogs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|w| self.is_mine(w, account_id))
                    .filter_map(|w| parse_worklog(&issue.key, w))
                    .collect();
                let total = field["total"].as_u64().unwrap_or(0);
                Some(IssueWithWorklogs { issue, my_worklogs, total })
            })
            .collect())
    }

    fn get_issue(&self, key: &IssueKey) -> Result<Issue> {
        // The per-key watchlist fetch requests `subtasks` too (R2 phase 1c):
        // a watched card that isn't assigned to me has no other way to get
        // its own open sub-tasks nested under it.
        let q = [("fields", ISSUE_FIELDS_WITH_SUBTASKS)];
        let v = self.send(self.http.get(self.url(&format!("/issue/{key}"))).query(&q), &format!("issue {key}"))?;
        parse_issue(&v).context("issue: unparseable")
    }

    fn my_worklogs(&self, key: &IssueKey, account_id: &str, window: Option<&Window>) -> Result<Vec<RemoteWorklog>> {
        let mut out = Vec::new();
        let mut start = 0u64;
        loop {
            let mut q = vec![("startAt", start.to_string()), ("maxResults", "1000".to_string())];
            if let Some(w) = window {
                // Jira filters on the worklog's `started` timestamp (epoch ms).
                let (after, before) = window_millis(w);
                q.push(("startedAfter", after.to_string()));
                q.push(("startedBefore", before.to_string()));
            }
            let v = self.send(
                self.http.get(self.url(&format!("/issue/{key}/worklog"))).query(&q),
                &format!("worklogs {key}"),
            )?;
            let list = v["worklogs"].as_array().cloned().unwrap_or_default();
            let n = list.len() as u64;
            out.extend(
                list.iter()
                    .filter(|w| self.is_mine(w, account_id))
                    .filter_map(|w| parse_worklog(key, w))
                    // Older Server / DC builds ignore `startedAfter`/`startedBefore`
                    // and return every worklog; keep the window either way.
                    .filter(|w| window.is_none_or(|win| win.contains(w.started.with_timezone(&Local).date_naive()))),
            );
            let total = v["total"].as_u64().unwrap_or(0);
            start += n;
            if n == 0 || start >= total {
                break;
            }
        }
        Ok(out)
    }

    fn add_worklog(&self, req: &NewWorklog) -> Result<RemoteWorklog> {
        let mut body = json!({
            "timeSpentSeconds": req.seconds,
            "started": req.started.format(STARTED_FMT).to_string(),
        });
        if !req.comment_paragraphs.is_empty() {
            body["comment"] = self.comment_body(&req.comment_paragraphs);
        }
        let v = self.send(
            self.http
                .post(self.url(&format!("/issue/{}/worklog", req.issue_key)))
                .query(&[("adjustEstimate", "leave")])
                .json(&body),
            &format!("add worklog {}", req.issue_key),
        )?;
        parse_worklog(&req.issue_key, &v).context("add worklog: unparseable response")
    }

    fn update_worklog(&self, worklog_id: &str, req: &NewWorklog) -> Result<RemoteWorklog> {
        let body = json!({
            "timeSpentSeconds": req.seconds,
            "started": req.started.format(STARTED_FMT).to_string(),
            // An explicit empty comment clears a previous one.
            "comment": self.comment_body(&req.comment_paragraphs),
        });
        let v = self.send(
            self.http
                .put(self.url(&format!("/issue/{}/worklog/{worklog_id}", req.issue_key)))
                .query(&[("adjustEstimate", "leave")])
                .json(&body),
            &format!("update worklog {} #{worklog_id}", req.issue_key),
        )?;
        parse_worklog(&req.issue_key, &v).context("update worklog: unparseable response")
    }

    fn delete_worklog(&self, issue_key: &IssueKey, worklog_id: &str) -> Result<()> {
        self.send(
            self.http
                .delete(self.url(&format!("/issue/{issue_key}/worklog/{worklog_id}")))
                .query(&[("adjustEstimate", "leave")]),
            &format!("delete worklog {issue_key} #{worklog_id}"),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(s: &str) -> IssueKey {
        IssueKey::parse(s).unwrap()
    }

    #[test]
    fn adf_text_one_line_per_paragraph() {
        let doc = json!({
            "type": "doc", "version": 1,
            "content": [
                { "type": "paragraph", "content": [{ "type": "text", "text": "fix expiry" }] },
                { "type": "paragraph", "content": [{ "type": "text", "text": "details" }] }
            ]
        });
        assert_eq!(adf_text(&doc), "fix expiry\ndetails");
        assert_eq!(adf_text(&Value::Null), "");
    }

    #[test]
    fn adf_doc_builds_one_paragraph_per_string() {
        let doc = adf_doc(&["a".to_string(), "b".to_string()]);
        assert_eq!(doc["type"], "doc");
        assert_eq!(doc["version"], 1);
        let paras = doc["content"].as_array().unwrap();
        assert_eq!(paras.len(), 2);
        assert_eq!(paras[0]["type"], "paragraph");
        assert_eq!(paras[0]["content"][0]["text"], "a");
        assert_eq!(paras[1]["content"][0]["text"], "b");
        assert!(adf_doc(&[])["content"].as_array().unwrap().is_empty());
    }

    #[test]
    fn extract_error_message_joins_error_messages() {
        let body = r#"{"errorMessages":["Issue does not exist","Nope"],"errors":{}}"#;
        assert_eq!(extract_error_message(body).as_deref(), Some("Issue does not exist; Nope"));
    }

    #[test]
    fn extract_error_message_formats_field_errors() {
        let body = r#"{"errorMessages":[],"errors":{"timeSpent":"Required"}}"#;
        assert_eq!(extract_error_message(body).as_deref(), Some("timeSpent: Required"));
        assert_eq!(extract_error_message("not json"), None);
        assert_eq!(extract_error_message(r#"{"errorMessages":[],"errors":{}}"#), None);
    }

    #[test]
    fn parse_worklog_handles_offset_and_missing_comment() {
        let w = json!({
            "id": "10042",
            "started": "2026-09-16T09:00:00.000+0700",
            "timeSpentSeconds": 3600
        });
        let parsed = parse_worklog(&key("A-1"), &w).unwrap();
        assert_eq!(parsed.id, "10042");
        assert_eq!(parsed.issue_key, key("A-1"));
        assert_eq!(parsed.seconds, 3600);
        assert_eq!(parsed.comment, "");
        assert_eq!(parsed.started.offset().local_minus_utc(), 7 * 3600);
        assert_eq!(parsed.started.to_rfc3339(), "2026-09-16T09:00:00+07:00");
        assert!(parse_worklog(&key("A-1"), &json!({ "id": "1" })).is_none());
    }

    #[test]
    fn parse_issue_reads_category_due_and_updated() {
        let v = json!({
            "key": "KAN-1",
            "fields": {
                "summary": "Fix auth",
                "status": { "name": "In Progress", "statusCategory": { "key": "indeterminate" } },
                "duedate": "2026-09-19",
                "updated": "2026-09-15T10:00:00.000+0700"
            }
        });
        let i = parse_issue(&v).expect("parses");
        assert_eq!(i.status_category, StatusCategory::Indeterminate);
        assert_eq!(i.due, NaiveDate::from_ymd_opt(2026, 9, 19));
        assert_eq!(i.updated, NaiveDate::from_ymd_opt(2026, 9, 15).unwrap(), "the date in the issue's own offset");
    }

    #[test]
    fn parse_issue_defaults_when_fields_missing() {
        let v = json!({
            "key": "KAN-2",
            "fields": { "summary": "S", "status": { "name": "To Do" }, "duedate": null }
        });
        let i = parse_issue(&v).expect("parses");
        assert_eq!(i.status_category, StatusCategory::New);
        assert_eq!(i.due, None);
        assert_eq!(i.updated, NaiveDate::from_ymd_opt(1970, 1, 1).unwrap(), "a fixed epoch, never today");
    }

    #[test]
    fn parse_issue_reads_subtask_parent() {
        let v = json!({
            "key": "KAN-15",
            "fields": {
                "summary": "Dev",
                "status": { "name": "To Do" },
                "issuetype": { "subtask": true },
                "parent": { "key": "KAN-12", "fields": { "summary": "Fix auth" } }
            }
        });
        let i = parse_issue(&v).expect("parses");
        assert_eq!(i.parent, Some(crate::domain::ParentRef { key: key("KAN-12"), summary: "Fix auth".into() }));
    }

    #[test]
    fn parse_issue_ignores_epic_parent() {
        let v = json!({
            "key": "KAN-20",
            "fields": {
                "summary": "Story",
                "status": { "name": "To Do" },
                "issuetype": { "subtask": false },
                "parent": { "key": "KAN-1", "fields": { "summary": "Some epic" } }
            }
        });
        let i = parse_issue(&v).expect("parses");
        assert_eq!(i.parent, None, "an issue whose parent is an Epic is not a sub-task");
    }

    #[test]
    fn parse_issue_reads_subtasks_list() {
        let v = json!({
            "key": "KAN-12",
            "fields": {
                "summary": "Fix auth",
                "status": { "name": "In Progress" },
                "subtasks": [
                    { "key": "KAN-15", "fields": { "summary": "Dev", "status": { "name": "In Progress", "statusCategory": { "key": "indeterminate" } } } },
                    { "key": "KAN-16", "fields": { "summary": "QA", "status": { "name": "Done", "statusCategory": { "key": "done" } } } }
                ]
            }
        });
        let i = parse_issue(&v).expect("parses");
        assert_eq!(i.subtasks.len(), 2);
        let dev = &i.subtasks[0];
        assert_eq!(dev.key, key("KAN-15"));
        assert_eq!(dev.summary, "Dev");
        assert_eq!(dev.status_category, StatusCategory::Indeterminate);
        assert_eq!(dev.parent, Some(crate::domain::ParentRef { key: key("KAN-12"), summary: "Fix auth".into() }));
        let qa = &i.subtasks[1];
        assert_eq!(qa.key, key("KAN-16"));
        assert_eq!(qa.status_category, StatusCategory::Done);
        assert_eq!(qa.parent, Some(crate::domain::ParentRef { key: key("KAN-12"), summary: "Fix auth".into() }));
    }

    #[test]
    fn parse_issue_returns_none_on_bad_key() {
        assert!(parse_issue(&json!({ "key": "not a key", "fields": {} })).is_none());
        assert!(parse_issue(&json!({ "fields": {} })).is_none());
        let ok = parse_issue(&json!({ "key": "kan-1", "fields": { "summary": "S", "status": { "name": "Done" } } })).unwrap();
        assert_eq!(ok.key, key("KAN-1"));
        assert_eq!(ok.summary, "S");
        assert_eq!(ok.status, "Done");
    }
}

#[cfg(test)]
mod adf_tests {
    use super::*;

    /// R3: a multi-line description round-trips through the Jira comment.
    #[test]
    fn a_hard_break_inside_a_paragraph_becomes_a_newline() {
        let doc = json!({
            "type": "doc", "version": 1,
            "content": [{ "type": "paragraph", "content": [
                { "type": "text", "text": "first" },
                { "type": "hardBreak" },
                { "type": "text", "text": "second" }
            ]}]
        });
        assert_eq!(adf_text(&doc), "first\nsecond");
    }

    #[test]
    fn a_trailing_hard_break_is_trimmed() {
        let doc = json!({
            "type": "doc", "version": 1,
            "content": [{ "type": "paragraph", "content": [
                { "type": "text", "text": "only line" },
                { "type": "hardBreak" }
            ]}]
        });
        assert_eq!(adf_text(&doc), "only line");
    }

    #[test]
    fn adf_doc_puts_each_line_in_its_own_paragraph_node() {
        let doc = adf_doc(&["a".to_string(), "b".to_string()]);
        let paras = doc["content"].as_array().expect("content array");
        assert_eq!(paras.len(), 2);
        assert_eq!(paras[0]["type"], "paragraph");
        assert_eq!(paras[1]["type"], "paragraph");
        assert_eq!(paras[0]["content"][0]["text"], "a");
        assert_eq!(paras[1]["content"][0]["text"], "b");
    }

    #[test]
    fn description_lines_survive_a_round_trip_through_adf() {
        let lines: Vec<String> = ["fix expiry", "also bumped the timeout", "see ABC-1"].iter().map(|s| s.to_string()).collect();
        assert_eq!(adf_text(&adf_doc(&lines)), lines.join("\n"));
    }
}

#[cfg(test)]
#[path = "jira_http_requests_tests.rs"]
mod requests_tests;
