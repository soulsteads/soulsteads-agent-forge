use super::*;
use std::collections::BTreeMap;

fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: BTreeMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    move |name| map.get(name).cloned()
}
fn policy(extra: &str) -> Policy {
    let raw = format!(r#"{{"home_id":"0123456789abcdef0123456789abcdef","actors":{{}}{extra}}}"#);
    serde_json::from_str(&raw).unwrap()
}
fn resolve(policy: &Policy, o: &Overrides, env: &[(&str, &str)]) -> Result<Settings> {
    Settings::resolve(PathBuf::from("/h"), policy, o, &env_of(env))
}

#[test]
fn home_precedence_flag_env_then_soulsteads_home() {
    let all = env_of(&[
        (ENV_HOME, "/env/home"),
        ("XDG_DATA_HOME", "/xdg"),
        (ENV_USER_HOME, "/u"),
    ]);
    assert_eq!(
        resolve_home(Some("/flag".into()), &all).unwrap(),
        Path::new("/flag")
    );
    assert_eq!(resolve_home(None, &all).unwrap(), Path::new("/env/home"));
    let xdg = env_of(&[("XDG_DATA_HOME", "/xdg"), (ENV_USER_HOME, "/u")]);
    assert_eq!(
        resolve_home(None, &xdg).unwrap(),
        Path::new("/u/.soulsteads/forge")
    );
    let user = env_of(&[(ENV_USER_HOME, "/u")]);
    assert_eq!(
        resolve_home(None, &user).unwrap(),
        Path::new("/u/.soulsteads/forge")
    );
    // XDG_DATA_HOME does not influence the new product configuration default.
    let relative = env_of(&[("XDG_DATA_HOME", "rel"), (ENV_USER_HOME, "/u")]);
    assert_eq!(
        resolve_home(None, &relative).unwrap(),
        Path::new("/u/.soulsteads/forge")
    );
    assert!(resolve_home(None, &env_of(&[])).is_err());
}

#[test]
fn pending_database_source_considers_startup_override_precedence() {
    let loaded = policy(r#","database":{"url_env":"QA_DB_PRESENT"}"#);
    let pending = policy(r#","database":{"url_env":"QA_DB_MISSING"}"#);
    let present = env_of(&[("QA_DB_PRESENT", "fixture-value")]);
    let runtime = Settings::resolve(
        PathBuf::from("/h"),
        &loaded,
        &Overrides::default(),
        &present,
    )
    .unwrap();
    let failure = runtime
        .pending_database_source_error(&pending, &present)
        .unwrap();
    assert!(failure.contains("QA_DB_MISSING") && !failure.contains("fixture-value"));
    assert_eq!(
        runtime.pending_database_source_error(
            &pending,
            &env_of(&[("QA_DB_MISSING", "fixture-value"),])
        ),
        None
    );
    assert_eq!(
        runtime.pending_database_source_error(
            &pending,
            &env_of(&[(ENV_DATABASE_URL, "fixture-value"),])
        ),
        None
    );
    let flag = Overrides {
        database_url: Some("fixture-value".into()),
        ..Default::default()
    };
    let runtime = Settings::resolve(PathBuf::from("/h"), &loaded, &flag, &present).unwrap();
    assert_eq!(
        runtime.pending_database_source_error(&pending, &|_| None),
        None
    );
}

#[test]
fn database_precedence_flag_env_config_url_then_url_env() {
    let configured = policy(r#","database":{"url":"postgresql://cfg@h/c"}"#);
    let flag = Overrides {
        database_url: Some("postgresql://flag@h/f".into()),
        ..Default::default()
    };
    let both = [(ENV_DATABASE_URL, "postgresql://env@h/e")];
    let s = resolve(&configured, &flag, &both).unwrap();
    assert_eq!(s.database.url().unwrap(), "postgresql://flag@h/f");
    let s = resolve(&configured, &Overrides::default(), &both).unwrap();
    assert_eq!(s.database.url().unwrap(), "postgresql://env@h/e");
    let s = resolve(&configured, &Overrides::default(), &[]).unwrap();
    assert_eq!(s.database.url().unwrap(), "postgresql://cfg@h/c");
}

#[test]
fn url_env_reads_the_named_variable_and_reports_when_it_is_unset() {
    let configured = policy(r#","database":{"url_env":"MY_FORGE_DB"}"#);
    let s = resolve(
        &configured,
        &Overrides::default(),
        &[("MY_FORGE_DB", "postgresql://named@h/n")],
    )
    .unwrap();
    assert_eq!(s.database.url().unwrap(), "postgresql://named@h/n");
    let error = resolve(&configured, &Overrides::default(), &[])
        .unwrap()
        .database
        .url()
        .unwrap_err()
        .to_string();
    assert!(error.contains("MY_FORGE_DB") && error.contains("not set"));
    // FORGE_DATABASE_URL outranks url_env.
    let s = resolve(
        &configured,
        &Overrides::default(),
        &[
            ("MY_FORGE_DB", "postgresql://named@h/n"),
            (ENV_DATABASE_URL, "postgresql://env@h/e"),
        ],
    )
    .unwrap();
    assert_eq!(s.database.url().unwrap(), "postgresql://env@h/e");
    assert!(
        resolve(
            &policy(r#","database":{"url":"postgresql://a@h/a","url_env":"X"}"#),
            &Overrides::default(),
            &[]
        )
        .is_err()
    );
    assert!(
        resolve(
            &policy(r#","database":{"url_env":"not a name"}"#),
            &Overrides::default(),
            &[]
        )
        .is_err()
    );
}

#[test]
fn a_missing_database_fails_clearly_and_never_defaults() {
    let s = resolve(&policy(""), &Overrides::default(), &[]).unwrap();
    let error = s.database.url().unwrap_err().to_string();
    for hint in ["--database-url", ENV_DATABASE_URL, "database.url_env"] {
        assert!(error.contains(hint), "{error}");
    }
    assert!(s.runtime_config(&policy("")).is_err());
}

#[test]
fn database_pool_and_timeout_default_and_are_bounded() {
    let s = resolve(&policy(""), &Overrides::default(), &[]).unwrap();
    assert_eq!(s.database.max_connections, DEFAULT_MAX_CONNECTIONS);
    assert_eq!(s.database.connect_timeout.as_secs(), 5);
    let tuned = policy(r#","database":{"max_connections":4,"connect_timeout_seconds":20}"#);
    let s = resolve(&tuned, &Overrides::default(), &[]).unwrap();
    assert_eq!(s.database.max_connections, 4);
    assert_eq!(s.database.connect_timeout.as_secs(), 20);
    assert!(
        resolve(
            &policy(r#","database":{"max_connections":1}"#),
            &Overrides::default(),
            &[]
        )
        .is_err()
    );
}

#[test]
fn paths_default_under_home_and_relative_values_resolve_against_home() {
    let s = resolve(&policy(""), &Overrides::default(), &[]).unwrap();
    assert_eq!(s.paths, Paths::defaults(Path::new("/h")));
    assert_eq!(s.paths.state, Path::new("/h/state"));
    assert_eq!(s.paths.outputs, Path::new("/h/state/outputs"));
    assert_eq!(s.paths.plugins, Path::new("/h/plugins"));
    let custom = policy(
        r#","paths":{"state":"data/st","logs":"/var/log/forge","dbos_admission":"adm/a.sqlite"}"#,
    );
    let s = resolve(&custom, &Overrides::default(), &[]).unwrap();
    assert_eq!(s.paths.state, Path::new("/h/data/st"));
    // Dependent defaults follow the relocated state directory.
    assert_eq!(s.paths.outputs, Path::new("/h/data/st/outputs"));
    assert_eq!(s.paths.harness, Path::new("/h/data/st/harness"));
    assert_eq!(
        s.paths.dbos_identity,
        Path::new("/h/data/st/dbos-identity.json")
    );
    assert_eq!(s.paths.logs, Path::new("/var/log/forge"));
    assert_eq!(s.paths.dbos_admission, Path::new("/h/adm/a.sqlite"));
    assert_eq!(s.paths.relative(&s.paths.state), Some("data/st".into()));
    assert_eq!(s.paths.relative(&s.paths.logs), None);
    // Environment beats config; a relative env value also resolves against home.
    let s = resolve(
        &custom,
        &Overrides::default(),
        &[("FORGE_STATE_DIR", "other")],
    )
    .unwrap();
    assert_eq!(s.paths.state, Path::new("/h/other"));
    assert!(
        resolve(
            &policy(r#","paths":{"cache":"../escape"}"#),
            &Overrides::default(),
            &[]
        )
        .is_err()
    );
}

#[test]
fn ensure_dirs_creates_private_directories_below_the_home() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("h");
    let custom = policy(r#","paths":{"state":"a/b","cache":"c/d"}"#);
    let s = Settings::resolve(home.clone(), &custom, &Overrides::default(), &|_| None).unwrap();
    s.paths.ensure_dirs().unwrap();
    use std::os::unix::fs::PermissionsExt;
    for dir in [
        &s.paths.state,
        &s.paths.outputs,
        &s.paths.effect_locks,
        &s.paths.harness,
        &s.paths.logs,
        &s.paths.plugins,
        &s.paths.cache,
        &home.join("a"),
        &home.join("c"),
    ] {
        let mode = std::fs::metadata(dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{dir:?}");
    }
}

#[test]
fn server_precedence_and_client_url_derivation() {
    let configured = policy(r#","server":{"host":"127.0.0.2","port":9001}"#);
    let s = resolve(&configured, &Overrides::default(), &[]).unwrap();
    assert_eq!(
        (s.server.host.to_string(), s.server.port),
        ("127.0.0.2".into(), 9001)
    );
    assert_eq!(s.server.url, "http://127.0.0.2:9001");
    let s = resolve(&configured, &Overrides::default(), &[(ENV_PORT, "9002")]).unwrap();
    assert_eq!(s.server.port, 9002);
    let flag = Overrides {
        port: Some(9003),
        ..Default::default()
    };
    let s = resolve(&configured, &flag, &[(ENV_PORT, "9002")]).unwrap();
    assert_eq!(s.server.port, 9003);
    let s = resolve(&policy(""), &Overrides::default(), &[]).unwrap();
    assert_eq!(s.server.url, "http://127.0.0.1:8110");
    let s = resolve(
        &policy(""),
        &Overrides::default(),
        &[(ENV_URL, "http://x:1")],
    )
    .unwrap();
    assert_eq!(s.server.url, "http://x:1");
    let v6 = policy(r#","server":{"host":"::1"}"#);
    assert_eq!(
        resolve(&v6, &Overrides::default(), &[]).unwrap().server.url,
        "http://[::1]:8110"
    );
    assert!(resolve(&policy(""), &Overrides::default(), &[(ENV_PORT, "x")]).is_err());
}

#[test]
fn client_url_reads_only_the_server_section_of_an_existing_config() {
    let home = tempfile::tempdir().unwrap();
    let none = |_: &str| None;
    assert_eq!(
        client_url(home.path(), &Overrides::default(), &none).unwrap(),
        "http://127.0.0.1:8110"
    );
    crate::safety::write_new(
        &config_file(home.path()),
        br#"{"server":{"port":9100},"unrelated":1}"#,
    )
    .unwrap();
    assert_eq!(
        client_url(home.path(), &Overrides::default(), &none).unwrap(),
        "http://127.0.0.1:9100"
    );
    let flag = Overrides {
        url: Some("http://flag:1".into()),
        ..Default::default()
    };
    assert_eq!(
        client_url(home.path(), &flag, &none).unwrap(),
        "http://flag:1"
    );
}

#[test]
fn dbos_identity_prefixes_and_runtime_config_follow_settings() {
    let p = policy(
        r#","dbos":{"application_prefix":"alpha","schema_prefix":"alpha_s","work_concurrency":3}"#,
    );
    let o = Overrides {
        database_url: Some("postgresql://u@127.0.0.1:5432/db".into()),
        ..Default::default()
    };
    let s = resolve(&p, &o, &[]).unwrap();
    let rc = s.runtime_config(&p).unwrap();
    assert_eq!(rc.application, "alpha-0123456789abcdef0123456789abcdef");
    assert_eq!(rc.schema, "alpha_s_0123456789abcdef0123456789abcdef");
    assert_eq!(rc.work_concurrency, 3);
    assert_eq!(rc.max_connections, DEFAULT_MAX_CONNECTIONS);
    let defaults = policy("");
    let s = resolve(&defaults, &o, &[]).unwrap();
    let rc = s.runtime_config(&defaults).unwrap();
    assert_eq!(rc.application, "forge-0123456789abcdef0123456789abcdef");
    assert_eq!(rc.schema, "forge_0123456789abcdef0123456789abcdef");
    assert!(resolve(&policy(r#","dbos":{"schema_prefix":"Bad-Name"}"#), &o, &[]).is_err());
}

#[test]
fn harness_path_and_cgroup_root_resolve_with_precedence() {
    let s = resolve(&policy(""), &Overrides::default(), &[]).unwrap();
    assert_eq!(s.harness_default_path, DEFAULT_HARNESS_PATH);
    assert_eq!(s.cgroup_root, Path::new(DEFAULT_CGROUP_ROOT));
    let p = policy(
        r#","harness":{"default_path":"/opt/bin:/bin"},"containment":{"cgroup_root":"/cg"}"#,
    );
    let s = resolve(&p, &Overrides::default(), &[]).unwrap();
    assert_eq!(s.harness_default_path, "/opt/bin:/bin");
    assert_eq!(s.cgroup_root, Path::new("/cg"));
    let s = resolve(&p, &Overrides::default(), &[(ENV_HARNESS_PATH, "/env/bin")]).unwrap();
    assert_eq!(s.harness_default_path, "/env/bin");
}

#[test]
fn existing_configs_without_the_new_sections_load_unchanged() {
    let legacy = r#"{"home_id":"0123456789abcdef0123456789abcdef","actors":{"operator":{"token":"t","capabilities":["read"],"types":["echo"]}},"models":{},"plugins":{},"runners":{}}"#;
    let p: Policy = serde_json::from_str(legacy).unwrap();
    let s = Settings::resolve(PathBuf::from("/h"), &p, &Overrides::default(), &|_| None).unwrap();
    assert_eq!(s.paths, Paths::defaults(Path::new("/h")));
    assert_eq!(s.server.url, "http://127.0.0.1:8110");
    assert_eq!(s.dbos.work_concurrency, 2);
    // Serializing back adds none of the new empty sections.
    let again = serde_json::to_value(&p).unwrap();
    for key in [
        "database",
        "paths",
        "server",
        "dbos",
        "harness",
        "containment",
    ] {
        assert!(again.get(key).is_none(), "{key}");
    }
    // The new sections are strict: an unknown key is refused.
    assert!(
        serde_json::from_str::<Policy>(
            r#"{"home_id":"0123456789abcdef0123456789abcdef","actors":{},"paths":{"bogus":"x"}}"#
        )
        .is_err()
    );
}
