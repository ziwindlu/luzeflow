use indexmap::IndexMap;
use luzeflow_core::{
    apply_rewrites, RewriteAction, RewriteError, RewriteRequest, RewriteRule,
    DEFAULT_MAX_BODY_BYTES,
};

#[test]
fn missing_matcher_is_error_not_passthrough() {
    let rule = RewriteRule::new(
        "bad",
        RewriteAction::SetHeader {
            name: "X".into(),
            value: "1".into(),
        },
    );
    let err = apply_rewrites(
        RewriteRequest {
            url: "https://example.com/".into(),
            headers: IndexMap::new(),
            body: b"x".to_vec(),
        },
        &[rule],
        DEFAULT_MAX_BODY_BYTES,
    )
    .unwrap_err();
    assert_eq!(err, RewriteError::MissingMatcher { id: "bad".into() });
}

#[test]
fn non_utf8_body_is_passthrough() {
    let rule = RewriteRule::new(
        "body",
        RewriteAction::ReplaceBody {
            from: "a".into(),
            to: "b".into(),
        },
    )
    .with_url_pattern(".*")
    .unwrap();
    let body = vec![0xff, 0xfe, 0xfd];
    let result = apply_rewrites(
        RewriteRequest {
            url: "https://example.com/".into(),
            headers: IndexMap::new(),
            body: body.clone(),
        },
        &[rule],
        DEFAULT_MAX_BODY_BYTES,
    )
    .unwrap();
    assert!(result.body_passthrough);
    assert_eq!(result.body, body);
}
