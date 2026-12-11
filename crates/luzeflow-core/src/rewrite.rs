use indexmap::IndexMap;
use regex::Regex;

pub const DEFAULT_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewriteRequest {
    pub url: String,
    pub headers: IndexMap<String, String>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewriteResult {
    pub url: String,
    pub headers: IndexMap<String, String>,
    pub body: Vec<u8>,
    pub matched: bool,
    pub body_passthrough: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewriteAction {
    SetHeader { name: String, value: String },
    ReplaceUrl { from: String, to: String },
    ReplaceBody { from: String, to: String },
}

#[derive(Debug, Clone)]
pub struct HeaderMatch {
    pub name: String,
    pub value: Regex,
}

#[derive(Debug, Clone)]
pub struct RewriteRule {
    pub id: String,
    url: Option<Regex>,
    header: Option<HeaderMatch>,
    pub action: RewriteAction,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RewriteError {
    #[error("rewrite rule `{id}` needs a URL or header matcher")]
    MissingMatcher { id: String },
    #[error("invalid regex in rule `{id}`: {message}")]
    InvalidRegex { id: String, message: String },
}

impl RewriteRule {
    pub fn new(id: impl Into<String>, action: RewriteAction) -> Self {
        Self {
            id: id.into(),
            url: None,
            header: None,
            action,
        }
    }

    pub fn with_url_pattern(mut self, pattern: &str) -> Result<Self, RewriteError> {
        self.url = Some(compile(&self.id, pattern)?);
        Ok(self)
    }

    pub fn with_header_match(mut self, name: &str, pattern: &str) -> Result<Self, RewriteError> {
        self.header = Some(HeaderMatch {
            name: name.to_string(),
            value: compile(&self.id, pattern)?,
        });
        Ok(self)
    }

    fn matches(&self, request: &RewriteRequest) -> bool {
        if self.url.is_none() && self.header.is_none() {
            return false;
        }
        if let Some(url) = &self.url {
            if !url.is_match(&request.url) {
                return false;
            }
        }
        if let Some(header) = &self.header {
            let Some(value) = header_value(&request.headers, &header.name) else {
                return false;
            };
            if !header.value.is_match(value) {
                return false;
            }
        }
        true
    }
}

/// Apply rewrite rules in order. Unmatched requests pass through unchanged.
/// Body replacements are skipped when `body` exceeds `max_body_bytes`.
pub fn apply_rewrites(
    request: RewriteRequest,
    rules: &[RewriteRule],
    max_body_bytes: usize,
) -> Result<RewriteResult, RewriteError> {
    for rule in rules {
        if rule.url.is_none() && rule.header.is_none() {
            return Err(RewriteError::MissingMatcher {
                id: rule.id.clone(),
            });
        }
    }

    let mut current = request;
    let mut matched = false;
    let mut body_passthrough = false;

    for rule in rules {
        if !rule.matches(&current) {
            continue;
        }
        matched = true;
        match &rule.action {
            RewriteAction::SetHeader { name, value } => {
                upsert_header(&mut current.headers, name, value);
            }
            RewriteAction::ReplaceUrl { from, to } => {
                current.url = current.url.replace(from, to);
            }
            RewriteAction::ReplaceBody { from, to } => {
                if current.body.len() > max_body_bytes {
                    body_passthrough = true;
                    continue;
                }
                let Ok(body) = std::str::from_utf8(&current.body) else {
                    body_passthrough = true;
                    continue;
                };
                current.body = body.replace(from, to).into_bytes();
            }
        }
    }

    Ok(RewriteResult {
        url: current.url,
        headers: current.headers,
        body: current.body,
        matched,
        body_passthrough,
    })
}

fn compile(id: &str, pattern: &str) -> Result<Regex, RewriteError> {
    Regex::new(pattern).map_err(|err| RewriteError::InvalidRegex {
        id: id.to_string(),
        message: err.to_string(),
    })
}

fn header_value<'a>(headers: &'a IndexMap<String, String>, name: &str) -> Option<&'a str> {
    headers.iter().find_map(|(key, value)| {
        if key.eq_ignore_ascii_case(name) {
            Some(value.as_str())
        } else {
            None
        }
    })
}

fn upsert_header(headers: &mut IndexMap<String, String>, name: &str, value: &str) {
    if let Some(existing) = headers
        .keys()
        .find(|key| key.eq_ignore_ascii_case(name))
        .cloned()
    {
        headers.insert(existing, value.to_string());
    } else {
        headers.insert(name.to_string(), value.to_string());
    }
}
