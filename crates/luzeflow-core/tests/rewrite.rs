use indexmap::IndexMap;
use luzeflow_core::{
    apply_rewrites, RewriteAction, RewriteRequest, RewriteRule, DEFAULT_MAX_BODY_BYTES,
};

fn headers(pairs: &[(&str, &str)]) -> IndexMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

fn request(url: &str, header_pairs: &[(&str, &str)], body: &str) -> RewriteRequest {
    RewriteRequest {
        url: url.to_string(),
        headers: headers(header_pairs),
        body: body.as_bytes().to_vec(),
    }
}

#[test]
fn url_match_rewrites_header() {
    let rule = RewriteRule::new(
        "ua",
        RewriteAction::SetHeader {
            name: "User-Agent".into(),
            value: "Luzeflow".into(),
        },
    )
    .with_url_pattern(r"^https://example\.com/api")
    .unwrap();

    let result = apply_rewrites(
        request(
            "https://example.com/api/v1",
            &[("User-Agent", "old")],
            "keep",
        ),
        &[rule],
        DEFAULT_MAX_BODY_BYTES,
    )
    .unwrap();

    assert!(result.matched);
    assert_eq!(
        result.headers.get("User-Agent").map(String::as_str),
        Some("Luzeflow")
    );
    assert_eq!(result.body, b"keep");
}

#[test]
fn header_match_rewrites_url() {
    let rule = RewriteRule::new(
        "host",
        RewriteAction::ReplaceUrl {
            from: "cdn.example.com".into(),
            to: "origin.example.com".into(),
        },
    )
    .with_header_match("Host", r"^cdn\.example\.com$")
    .unwrap();

    let result = apply_rewrites(
        request(
            "https://cdn.example.com/app.js",
            &[("Host", "cdn.example.com")],
            "",
        ),
        &[rule],
        DEFAULT_MAX_BODY_BYTES,
    )
    .unwrap();

    assert!(result.matched);
    assert_eq!(result.url, "https://origin.example.com/app.js");
}

#[test]
fn unmatched_request_passes_through() {
    let original = request("https://example.com/", &[("Accept", "*/*")], "body");
    let rule = RewriteRule::new(
        "only-api",
        RewriteAction::ReplaceBody {
            from: "body".into(),
            to: "changed".into(),
        },
    )
    .with_url_pattern(r"/api/")
    .unwrap();

    let result = apply_rewrites(original.clone(), &[rule], DEFAULT_MAX_BODY_BYTES).unwrap();
    assert!(!result.matched);
    assert_eq!(result.url, original.url);
    assert_eq!(result.headers, original.headers);
    assert_eq!(result.body, original.body);
}

#[test]
fn body_over_two_megabytes_is_not_rewritten() {
    let body = vec![b'a'; DEFAULT_MAX_BODY_BYTES + 1];
    let rule = RewriteRule::new(
        "body",
        RewriteAction::ReplaceBody {
            from: "a".into(),
            to: "b".into(),
        },
    )
    .with_url_pattern(".*")
    .unwrap();

    let result = apply_rewrites(
        RewriteRequest {
            url: "https://example.com/large".into(),
            headers: IndexMap::new(),
            body: body.clone(),
        },
        &[rule],
        DEFAULT_MAX_BODY_BYTES,
    )
    .unwrap();

    assert!(result.matched);
    assert!(result.body_passthrough);
    assert_eq!(result.body, body);
}

#[test]
fn body_within_limit_is_rewritten() {
    let rule = RewriteRule::new(
        "body",
        RewriteAction::ReplaceBody {
            from: "hello".into(),
            to: "hola".into(),
        },
    )
    .with_url_pattern(".*")
    .unwrap();

    let result = apply_rewrites(
        request("https://example.com/", &[], "hello"),
        &[rule],
        DEFAULT_MAX_BODY_BYTES,
    )
    .unwrap();

    assert_eq!(result.body, b"hola");
    assert!(!result.body_passthrough);
}
