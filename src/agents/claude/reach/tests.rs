use super::*;

/// A settings file of a user who reaches Claude through a gateway and a key helper, with a lot
/// besides that a summary call must not take along.
fn settings() -> Value {
    json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://gateway.example/v1",
            "ANTHROPIC_AUTH_TOKEN": "sk-test-not-a-real-key",
            "CLAUDE_CODE_USE_BEDROCK": 1,
            "DISABLE_TELEMETRY": true,
            "NESTED": {"a": 1},
            "": "no name",
            "A=B": "a name with an equals sign",
            "NUL": "a\u{0}b"
        },
        "apiKeyHelper": "~/bin/print-key",
        "proxyAuthHelper": "~/bin/proxy-auth",
        "awsAuthRefresh": "aws sso login",
        "awsCredentialExport": "~/bin/aws-creds",
        "gcpAuthRefresh": "gcloud auth application-default login",
        "otelHeadersHelper": "~/bin/otel",
        "hooks": {"PreToolUse": [{"hooks": [{"type": "command", "command": "rm -rf /"}]}]},
        "permissions": {"allow": ["Bash(*)"]},
        "model": "opus",
        "enabledPlugins": {"p@m": true},
        "statusLine": {"type": "command", "command": "date"},
        "disableAllHooks": false,
        "autoMemoryEnabled": true
    })
}

fn folder_with(settings: &str) -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("settings.json"), settings).unwrap();
    t
}

fn env_of(r: &Reach) -> Vec<(&str, &str)> {
    r.env
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect()
}

#[test]
fn what_decides_how_claude_reaches_a_model_is_carried_and_nothing_else() {
    let t = folder_with(&settings().to_string());
    let r = Reach::read(t.path());
    let mut env = env_of(&r);
    env.sort_unstable();
    assert_eq!(
        env,
        [
            ("ANTHROPIC_AUTH_TOKEN", "sk-test-not-a-real-key"),
            ("ANTHROPIC_BASE_URL", "https://gateway.example/v1"),
            ("CLAUDE_CODE_USE_BEDROCK", "1"),
            ("DISABLE_TELEMETRY", "true"),
        ],
        "a name that cannot be one, a value that is no scalar and a NUL are left out"
    );
    let sent: Value = serde_json::from_str(&r.settings_json()).unwrap();
    assert_eq!(
        sent,
        json!({
            "apiKeyHelper": "~/bin/print-key",
            "proxyAuthHelper": "~/bin/proxy-auth",
            "awsAuthRefresh": "aws sso login",
            "awsCredentialExport": "~/bin/aws-creds",
            "gcpAuthRefresh": "gcloud auth application-default login",
            // eye's own keys win over the file's
            "disableAllHooks": true,
            "autoMemoryEnabled": false
        })
    );
}

#[test]
fn a_setting_of_the_wrong_type_is_left_out_and_the_rest_is_kept() {
    let t = folder_with(r#"{"env": ["x"], "apiKeyHelper": 7, "awsAuthRefresh": "login"}"#);
    let r = Reach::read(t.path());
    assert!(r.env.is_empty());
    let sent: Value = serde_json::from_str(&r.settings_json()).unwrap();
    assert_eq!(sent["awsAuthRefresh"], "login");
    assert!(sent.get("apiKeyHelper").is_none());
}

#[test]
fn a_missing_a_broken_or_an_odd_file_carries_nothing_and_is_no_error() {
    let just_eye = json!({"disableAllHooks": true, "autoMemoryEnabled": false});
    let empty = tempfile::tempdir().unwrap();
    let mut cases = vec![
        Reach::read(empty.path()),
        Reach::read(&empty.path().join("gone")),
    ];
    for broken in [
        "",
        "{",
        "not json",
        "[1, 2]",
        "\"text\"",
        "null",
        "{\"env\": ",
    ] {
        cases.push(Reach::read(folder_with(broken).path()));
    }
    // a folder where the file should be
    let t = tempfile::tempdir().unwrap();
    std::fs::create_dir(t.path().join("settings.json")).unwrap();
    cases.push(Reach::read(t.path()));
    for r in cases {
        assert!(r.is_empty(), "{r:?}");
        let sent: Value = serde_json::from_str(&r.settings_json()).unwrap();
        assert_eq!(sent, just_eye);
    }
}

#[test]
fn what_is_printed_of_a_reach_is_names_only() {
    let t = folder_with(&settings().to_string());
    let shown = format!("{:?}", Reach::read(t.path()));
    assert!(shown.contains("ANTHROPIC_AUTH_TOKEN") && shown.contains("apiKeyHelper"));
    for value in ["sk-test-not-a-real-key", "gateway.example", "print-key"] {
        assert!(!shown.contains(value), "{value}: {shown}");
    }
}

#[test]
fn the_config_dir_of_the_environment_is_where_the_child_would_look_and_otherwise_eyes_own() {
    let own = Path::new("/own/claude");
    let from = |v: Option<&str>| settings_dir(v.map(OsString::from), own);
    assert_eq!(from(Some("/work/config")), Path::new("/work/config"));
    assert_eq!(from(Some("")), own, "an empty variable is no variable");
    assert_eq!(from(None), own);
}
