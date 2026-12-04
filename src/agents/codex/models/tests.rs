use super::*;

/// The cache as a real Codex 0.173 writes it, sanitised: five models, two of them listed.
const CACHE: &str = include_str!("../../../../tests/fixtures/codex-models-cache.json");

#[test]
fn the_models_marked_list_are_the_ones_codex_lists_in_its_own_order() {
    assert_eq!(parse(CACHE), ["gpt-6-luna", "gpt-5.6-luna"]);
}

#[test]
fn a_cache_in_another_shape_lists_nothing() {
    for text in [
        "",
        "not json",
        "{}",
        r#"{"models": "none"}"#,
        r#"{"models": [{"slug": "x"}]}"#,
        r#"[{"visibility": "list"}]"#,
        r#"{"models": [{"slug": 7, "visibility": "list"}]}"#,
    ] {
        assert!(parse(text).is_empty(), "{text}");
    }
    // an array on its own, as an older Codex may keep it, and models with no priority
    assert_eq!(
        parse(
            r#"[{"slug": "b", "visibility": "list"}, {"slug": "a", "visibility": "list", "priority": 1}]"#
        ),
        ["a", "b"]
    );
}

#[test]
fn the_cache_in_a_folder_is_read_and_a_missing_one_is_no_list() {
    let t = tempfile::tempdir().unwrap();
    assert!(listed(t.path()).is_empty());
    assert!(listed(&t.path().join("gone")).is_empty());
    std::fs::write(t.path().join("models_cache.json"), CACHE).unwrap();
    assert_eq!(listed(t.path()), ["gpt-6-luna", "gpt-5.6-luna"]);
}
