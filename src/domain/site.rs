use anyhow::{Result, bail};
use std::fmt;

/// Normalised Jira base URL: `https://host[:port][/context]`.
///
/// Cloud sites live at the root of `*.atlassian.net`, so any path pasted with
/// them is UI noise and dropped. A self-hosted Jira (Server / Data Center)
/// may sit on its own subdomain (`https://jira.corp.com`) or under a context
/// path (`https://corp.com/jira`); the context path is kept, and only the UI
/// part of a pasted link (`/browse/X-1`, `/secure/Dashboard.jspa`, …) goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteUrl(String);

/// Which Jira product a site runs: they differ in API version, paging,
/// user ids, comment format and how a token is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Deployment {
    /// Jira Cloud: REST v3, `accountId`, ADF comments, email + API token.
    #[default]
    Cloud,
    /// Self-hosted Jira Server / Data Center: REST v2, user `key`, plain-text
    /// comments, a personal access token (Bearer) or username + password.
    Server,
}

impl Deployment {
    pub fn as_str(self) -> &'static str {
        match self {
            Deployment::Cloud => "cloud",
            Deployment::Server => "server",
        }
    }

    /// `"cloud"` / `"server"` (also `"datacenter"`, `"dc"`, `"onprem"`).
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().replace(['-', '_', ' '], "").as_str() {
            "cloud" => Some(Deployment::Cloud),
            "server" | "datacenter" | "dc" | "onprem" | "onpremise" | "selfhosted" => Some(Deployment::Server),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Deployment::Cloud => "Jira Cloud",
            Deployment::Server => "Server / Data Center",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            Deployment::Cloud => Deployment::Server,
            Deployment::Server => Deployment::Cloud,
        }
    }
}

/// First path segments of Jira's own pages; everything from here on is a
/// pasted link, not the context path.
const UI_SEGMENTS: [&str; 10] = ["browse", "secure", "projects", "rest", "plugins", "issues", "servicedesk", "software", "dashboards", "login"];

impl SiteUrl {
    /// Accepts `company.atlassian.net`, `https://jira.co.com/browse/X-1`,
    /// `https://corp.com/jira/browse/X-1`, etc. Rejects `http://` (except
    /// loopback) and hosts without a dot.
    pub fn parse(input: &str) -> Result<Self> {
        let raw = input.trim();
        // ASCII lowercasing keeps byte offsets, so the path can be cut from
        // `raw` with its case intact (context paths are case-sensitive).
        let s = raw.to_ascii_lowercase();
        if s.is_empty() {
            bail!("site is required");
        }
        let (scheme, skip) = if s.starts_with("https://") {
            ("https", "https://".len())
        } else if let Some(r) = s.strip_prefix("http://") {
            if is_loopback(r) {
                ("http", "http://".len())
            } else {
                bail!("must be https");
            }
        } else if s.contains("://") {
            bail!("must be https");
        } else {
            ("https", 0)
        };
        let rest = &s[skip..];
        let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let host_port = &rest[..host_end];
        if host_port.is_empty() {
            bail!("host is required");
        }
        let (host, port) = match host_port.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (host_port, None),
        };
        if !host.contains('.') && host != "localhost" {
            bail!("host needs a domain, e.g. company.atlassian.net");
        }
        if !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
            || host.starts_with('.')
            || host.ends_with('.')
        {
            bail!("invalid host '{host}'");
        }
        if let Some(p) = port
            && (p.is_empty() || !p.chars().all(|c| c.is_ascii_digit())) {
                bail!("invalid port '{p}'");
            }
        let path = if is_cloud_host(host) { String::new() } else { context_path(&raw[skip + host_end..]) };
        Ok(Self(format!("{scheme}://{host_port}{path}")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Host without port or path.
    pub fn host(&self) -> &str {
        let rest = self.0.split_once("://").map(|(_, r)| r).unwrap_or(&self.0);
        let host_port = rest.split('/').next().unwrap_or("");
        host_port.rsplit_once(':').map(|(h, _)| h).unwrap_or(host_port)
    }

    /// Best guess from the URL alone: Atlassian-hosted (and loopback, the
    /// dev/fake server) means Cloud, anything else is self-hosted.
    pub fn likely_deployment(&self) -> Deployment {
        let host = self.host();
        if is_cloud_host(host) || host == "localhost" || host == "127.0.0.1" {
            Deployment::Cloud
        } else {
            Deployment::Server
        }
    }
}

fn is_cloud_host(host: &str) -> bool {
    host.ends_with(".atlassian.net") || host.ends_with(".jira.com")
}

/// `/jira/browse/X-1?x` → `/jira`; `/` → ``. Stops at the first Jira UI
/// segment, at a page name (`Dashboard.jspa`), or at anything that isn't a
/// plain path word.
fn context_path(path: &str) -> String {
    let path = path.split(['?', '#']).next().unwrap_or("");
    let mut out = String::new();
    for seg in path.split('/').filter(|s| !s.is_empty()) {
        let lower = seg.to_ascii_lowercase();
        if UI_SEGMENTS.contains(&lower.as_str()) || !seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            break;
        }
        out.push('/');
        out.push_str(seg);
    }
    out
}

/// Plain http is tolerated only for a local dev/fake server.
fn is_loopback(rest: &str) -> bool {
    let host = rest.split(['/', ':', '?', '#']).next().unwrap_or("");
    host == "localhost" || host == "127.0.0.1"
}

impl fmt::Display for SiteUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalises() {
        assert_eq!(SiteUrl::parse("acme.atlassian.net").unwrap().as_str(), "https://acme.atlassian.net");
        assert_eq!(
            SiteUrl::parse("https://acme.atlassian.net/jira/software/projects/X").unwrap().as_str(),
            "https://acme.atlassian.net"
        );
        assert_eq!(SiteUrl::parse("HTTPS://Jira.Co.com/").unwrap().as_str(), "https://jira.co.com");
        assert_eq!(SiteUrl::parse("jira.co.com:8443/browse/X-1").unwrap().as_str(), "https://jira.co.com:8443");
    }
    #[test]
    fn keeps_a_self_hosted_context_path() {
        assert_eq!(SiteUrl::parse("https://corp.com/jira").unwrap().as_str(), "https://corp.com/jira");
        assert_eq!(SiteUrl::parse("https://corp.com/jira/").unwrap().as_str(), "https://corp.com/jira");
        assert_eq!(SiteUrl::parse("https://corp.com/jira/browse/OPS-7").unwrap().as_str(), "https://corp.com/jira");
        assert_eq!(SiteUrl::parse("https://corp.com/tools/Jira/secure/Dashboard.jspa").unwrap().as_str(), "https://corp.com/tools/Jira");
        assert_eq!(SiteUrl::parse("corp.com:8443/jira/projects/OPS?x=1").unwrap().as_str(), "https://corp.com:8443/jira");
        assert_eq!(SiteUrl::parse("https://JIRA.Corp.com/Dashboard.jspa").unwrap().as_str(), "https://jira.corp.com");
        assert_eq!(SiteUrl::parse("https://jira.corp.com/rest/api/2/myself").unwrap().as_str(), "https://jira.corp.com");
    }
    #[test]
    fn host_and_likely_deployment() {
        let cloud = SiteUrl::parse("acme.atlassian.net").unwrap();
        assert_eq!(cloud.host(), "acme.atlassian.net");
        assert_eq!(cloud.likely_deployment(), Deployment::Cloud);
        let dc = SiteUrl::parse("https://corp.com:8443/jira").unwrap();
        assert_eq!(dc.host(), "corp.com");
        assert_eq!(dc.likely_deployment(), Deployment::Server);
        assert_eq!(SiteUrl::parse("https://jira.corp.com").unwrap().likely_deployment(), Deployment::Server);
        assert_eq!(SiteUrl::parse("http://127.0.0.1:9000").unwrap().likely_deployment(), Deployment::Cloud);
    }
    #[test]
    fn deployment_round_trips() {
        for d in [Deployment::Cloud, Deployment::Server] {
            assert_eq!(Deployment::parse(d.as_str()), Some(d));
        }
        assert_eq!(Deployment::parse("Data Center"), Some(Deployment::Server));
        assert_eq!(Deployment::parse("on-prem"), Some(Deployment::Server));
        assert_eq!(Deployment::parse("nope"), None);
    }
    #[test]
    fn rejects() {
        assert!(SiteUrl::parse("http://acme.atlassian.net").is_err());
        assert!(SiteUrl::parse("").is_err());
        assert_eq!(SiteUrl::parse("http://localhost:8080/browse/X-1").unwrap().as_str(), "http://localhost:8080");
        assert_eq!(SiteUrl::parse("http://localhost:8080/jira").unwrap().as_str(), "http://localhost:8080/jira");
        assert!(SiteUrl::parse("http://jira.co.com").is_err());
        assert!(SiteUrl::parse("https://").is_err());
        assert!(SiteUrl::parse("ftp://a.b").is_err());
        assert!(SiteUrl::parse("a.b:xx").is_err());
    }
}
