//! One test, because TOKWISP_HOME belongs to the whole process.
use std::fs;
use tokwisp_store::*;

#[test]
fn config_lifecycle() {
    let base = std::env::temp_dir().join(format!("tokwisp-config-{}", std::process::id()));
    let (home_dir, repo) = (base.join("home"), base.join("my repo"));
    fs::create_dir_all(repo.join("src/deep")).unwrap();
    fs::create_dir_all(repo.join(".git")).unwrap();
    std::env::set_var("TOKWISP_HOME", &home_dir);
    assert_eq!(home(), home_dir);

    // Defaults without any file, and nothing is created by reading.
    let c = Config::load(None).unwrap();
    assert_eq!(c, Config::default());
    assert_eq!(
        (
            c.mode.as_str(),
            c.min_tokens,
            c.retention_days,
            c.max_store_mb
        ),
        ("balanced", 200, 14, 512)
    );
    assert_eq!(
        (c.memory_days, c.redact, c.dashboard_port),
        (90, true, 7420)
    );
    assert!(!home_dir.exists());

    let saved = Config {
        min_tokens: 300,
        exclude: vec!["vim".into()],
        ..Config::default()
    };
    saved.save().unwrap();
    assert_eq!(Config::load(None).unwrap(), saved);
    assert_eq!(
        fs::read_dir(&home_dir).unwrap().count(),
        1,
        "no temporary file stays"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&home_dir), 0o700);
        assert_eq!(mode(&home_dir.join("config.json")), 0o600);
    }

    // A project may tune four things...
    let project = repo.join(".tokwisp.json");
    fs::write(
        &project,
        r#"{"mode":"safe","min_tokens":50,"exclude":["less"]}"#,
    )
    .unwrap();
    let c = Config::load(Some(&repo)).unwrap();
    assert_eq!(
        (c.mode.as_str(), c.min_tokens, c.exclude),
        ("safe", 50, vec!["vim".to_string(), "less".into()])
    );
    // ...but never weaken the user's choices.
    for text in [
        r#"{"redact":false}"#,
        r#"{"extreme_opt_in":true,"mode":"extreme"}"#,
        r#"{"mode":"turbo"}"#,
        "{",
        "[]",
    ] {
        fs::write(&project, text).unwrap();
        assert!(Config::load(Some(&repo)).is_err(), "{text}");
    }
    fs::write(&project, r#"{"mode":"extreme"}"#).unwrap();
    assert_eq!(Config::load(Some(&repo)).unwrap().mode, "aggressive");
    Config {
        extreme_opt_in: true,
        ..Config::default()
    }
    .save()
    .unwrap();
    assert_eq!(Config::load(Some(&repo)).unwrap().mode, "extreme");
    Config {
        enabled: false,
        ..Config::default()
    }
    .save()
    .unwrap();
    fs::write(&project, r#"{"enabled":true}"#).unwrap();
    assert!(!Config::load(Some(&repo)).unwrap().enabled);

    // Refused values leave the old file alone.
    assert!(Config {
        mode: "extreme".into(),
        ..Config::default()
    }
    .save()
    .is_err());
    assert!(Config {
        retention_days: 0,
        ..Config::default()
    }
    .save()
    .is_err());
    assert!(!Config::load(None).unwrap().enabled);

    fs::write(home_dir.join("config.json"), r#"{"version":9,"later":1}"#).unwrap();
    let e = Config::load(None).unwrap_err();
    assert!(e.contains("tokwisp update"), "{e}");
    // Older files get the new defaults, newer ones are refused instead of damaged.
    let file = home_dir.join("config.json");
    fs::write(&file, r#"{"version":0,"mode":"safe"}"#).unwrap();
    assert_eq!(
        Config::load(None).unwrap(),
        Config {
            mode: "safe".into(),
            ..Config::default()
        }
    );
    for text in [r#"{"version":99}"#, r#"{"mod":"safe"}"#, "", "null"] {
        fs::write(&file, text).unwrap();
        assert!(Config::load(None).is_err(), "{text:?}");
    }

    // Projects: the git root decides, from anywhere inside.
    let root = fs::canonicalize(&repo).unwrap();
    assert_eq!(project_root(&repo.join("src/deep")), root);
    let id = project_id(&repo.join("src/deep"));
    assert_eq!(id, project_id(&repo));
    let hash = id.strip_prefix("my-repo-").expect(&id);
    assert!(hash.len() == 8 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(id, project_id(&base));

    Store::open().unwrap();
    assert!(home_dir.join("tokwisp.db").exists());
    fs::remove_dir_all(&base).unwrap();
}
