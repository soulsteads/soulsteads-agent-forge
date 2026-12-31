use super::*;

#[test]
fn opencode_one_shot_uses_native_workspace_and_private_server_on_v2() {
    let profile: RunnerProfile = serde_json::from_value(json!({
        "adapter": "opencode", "executable": "/bin/true",
        "provider": "fixture", "model": "test-model"
    }))
    .unwrap();
    let workspace = Path::new("/fixture/workspace");
    let plan = build(
        &profile,
        "workspace-write",
        workspace,
        Path::new("/fixture/result"),
        "prompt",
        opencode_standalone("opencode v2.4.2").unwrap(),
    );
    assert_eq!(
        plan.argv,
        [
            "run",
            "--format",
            "json",
            "--standalone",
            "--model",
            "fixture/test-model",
            "--",
            "prompt"
        ]
    );
    let legacy = build(
        &profile,
        "read-only",
        workspace,
        Path::new("/fixture/result"),
        "prompt",
        opencode_standalone("1.19.3").unwrap(),
    );
    assert_eq!(
        &legacy.argv[..5],
        ["run", "--format", "json", "--dir", "/fixture/workspace"]
    );
    assert_eq!(opencode_standalone("opencode v3.0.0"), None);
    assert_eq!(opencode_standalone("opencode v2.x"), None);
}

#[tokio::test]
async fn opencode_version_redaction_does_not_change_availability() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = tempfile::tempdir().unwrap();
    let executable = fixture.path().join("fixture-opencode");
    std::fs::write(&executable, "#!/bin/sh\nprintf 'opencode v2.4.2\\n'\n").unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
    // Feed the probe a synthetic scrub value without changing process env.
    let profile: RunnerProfile = serde_json::from_value(json!({
        "adapter": "opencode", "executable": executable,
        "env": {"FIXTURE_PASSWORD": "opencode"}, "env_passthrough": []
    }))
    .unwrap();
    let observed = probe_observation(&profile).await;
    assert_eq!(observed.probe.version.as_deref(), Some("[redacted] v2.4.2"));
    assert!(observed.probe.available);
    assert!(observed.standalone_opencode);
}

#[test]
fn opencode_acp_retains_profile_argument_compatibility() {
    for arg in ["--directory", "--server", "--worktree", "-w"] {
        let profile: RunnerProfile = serde_json::from_value(json!({
            "adapter": "opencode-acp", "executable": "/bin/true", "args": [arg]
        }))
        .unwrap();
        assert!(
            profile.validate("test").is_ok(),
            "unexpected rejection: {arg}"
        );
    }
}

#[test]
fn opencode_one_shot_refuses_server_and_workspace_overrides() {
    for arg in [
        "--server=https://example.invalid",
        "--worktree",
        "-w",
        "--standalone=false",
        "--no-standalone",
    ] {
        let profile: RunnerProfile = serde_json::from_value(json!({
            "adapter": "opencode", "executable": "/bin/true", "args": [arg]
        }))
        .unwrap();
        assert!(profile.validate("test").is_err());
    }
}

fn fixture_deadline() -> Instant {
    Instant::now() + Duration::from_secs(2)
}

#[tokio::test]
async fn successor_failed_stdin_admission_retains_controller_pipe() {
    // One short write, then the gate refuses. A duplex stream and inert
    // bytes exercise ownership without starting a child or an action.
    for capacity in [1, 64] {
        let (writer, mut reader) = tokio::io::duplex(capacity);
        let mut owned = Some(writer);
        let (audit, audited) = tokio::sync::oneshot::channel();
        audit.send(()).unwrap();
        let checks = std::cell::Cell::new(0);
        let result = feed_one_shot(
            &mut owned,
            Some("inert"),
            audited,
            fixture_deadline(),
            || {
                checks.set(checks.get() + 1);
                if checks.get() == 1 {
                    Ok(())
                } else {
                    Err(std::io::Error::other(HarnessDenial::Fenced))
                }
            },
        )
        .await;
        assert!(
            matches!(result, Err(error) if error.downcast_ref::<HarnessDenial>() == Some(&HarnessDenial::Fenced))
        );
        assert!(
            owned.is_some(),
            "failed delivery must retain the pipe for cleanup"
        );
        let mut bytes = vec![0; capacity.min(5)];
        reader.read_exact(&mut bytes).await.unwrap();
        assert_eq!(bytes, b"inert"[..bytes.len()]);
        let mut pending_read = Box::pin(reader.read(&mut bytes));
        assert!(
            futures::poll!(&mut pending_read).is_pending(),
            "EOF was withheld"
        );
    }
}

#[tokio::test]
async fn successor_cancelled_stdin_future_retains_controller_pipe() {
    let (writer, _reader) = tokio::io::duplex(1);
    let mut owned = Some(writer);
    let (audit, audited) = tokio::sync::oneshot::channel();
    audit.send(()).unwrap();
    let mut pending = Box::pin(feed_one_shot(
        &mut owned,
        Some("inert"),
        audited,
        fixture_deadline(),
        || Ok(()),
    ));
    assert!(futures::poll!(&mut pending).is_pending());
    drop(pending);
    assert!(
        owned.is_some(),
        "a cancelled write must retain the pipe for cleanup"
    );
}

#[tokio::test]
async fn renewal_stdin_delivery_requires_audit_and_complete_write() {
    let (audit, audited) = tokio::sync::oneshot::channel();
    drop(audit);
    let mut writer = Some(tokio::io::sink());
    assert!(
        feed_one_shot(
            &mut writer,
            Some("ordinary prompt"),
            audited,
            fixture_deadline(),
            || Ok(())
        )
        .await
        .is_err()
    );
    let (audit, audited) = tokio::sync::oneshot::channel();
    audit.send(()).unwrap();
    let (writer, reader) = tokio::io::duplex(64);
    let mut writer = Some(writer);
    drop(reader);
    assert!(
        feed_one_shot(
            &mut writer,
            Some("ordinary prompt"),
            audited,
            fixture_deadline(),
            || Ok(())
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn renewal_prompt_delivery_distinguishes_eof_authority_and_argv() {
    let (audit, audited) = tokio::sync::oneshot::channel();
    audit.send(()).unwrap();
    let (writer, mut reader) = tokio::io::duplex(64);
    let mut writer = Some(writer);
    assert!(matches!(
        feed_one_shot(
            &mut writer,
            Some("ordinary prompt"),
            audited,
            fixture_deadline(),
            || Ok(())
        )
        .await
        .unwrap(),
        PromptDelivery::StdinConfirmed
    ));
    assert!(writer.is_none());
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes).await.unwrap();
    assert_eq!(bytes, b"ordinary prompt");

    let (audit, audited) = tokio::sync::oneshot::channel();
    audit.send(()).unwrap();
    let check = std::cell::Cell::new(false);
    let failure = feed_one_shot(
        &mut Some(tokio::io::sink()),
        Some("ordinary prompt"),
        audited,
        fixture_deadline(),
        || {
            if check.replace(true) {
                Err(std::io::Error::other(HarnessDenial::Fenced))
            } else {
                Ok(())
            }
        },
    )
    .await;
    assert!(
        matches!(failure, Err(error) if error.downcast_ref::<HarnessDenial>() == Some(&HarnessDenial::Fenced))
    );

    let (audit, audited) = tokio::sync::oneshot::channel();
    drop(audit);
    assert!(matches!(
        feed_one_shot(
            &mut Some(tokio::io::sink()),
            None,
            audited,
            fixture_deadline(),
            || panic!("argv does not write stdin")
        )
        .await
        .unwrap(),
        PromptDelivery::Argument
    ));
}

#[tokio::test]
async fn pending_prompt_write_rechecks_authority_before_releasing_bytes() {
    use crate::flow_effects::authorize_harness_ready;
    use std::{
        cell::{Cell, RefCell},
        io,
        pin::Pin,
        task::{Context, Poll},
        time::{Duration, Instant},
    };
    struct Recorder<'a> {
        pending_once: bool,
        accepted: &'a RefCell<Vec<u8>>,
    }
    impl tokio::io::AsyncWrite for Recorder<'_> {
        fn poll_write(
            mut self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
            data: &[u8],
        ) -> Poll<io::Result<usize>> {
            if std::mem::take(&mut self.pending_once) {
                return Poll::Pending;
            }
            self.accepted.borrow_mut().extend_from_slice(data);
            Poll::Ready(Ok(data.len()))
        }
        fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
        fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }
    let start = Instant::now();
    let deadline = start + Duration::from_secs(1);
    let now = Cell::new(start);
    let authorize =
        || authorize_harness_ready(deadline, now.get(), Some(false)).map_err(io::Error::other);
    let accepted = RefCell::new(Vec::new());
    let mut recorder = Recorder {
        pending_once: true,
        accepted: &accepted,
    };
    let mut writing = Box::pin(write_authorized(
        &mut recorder,
        b"inert",
        deadline,
        authorize,
    ));
    assert!(futures::poll!(&mut writing).is_pending());
    now.set(deadline);
    assert!(writing.await.unwrap_err().to_string().contains("timed_out"));
    assert!(accepted.borrow().is_empty());
    now.set(start);
    write_authorized(&mut recorder, b"inert", deadline, authorize)
        .await
        .unwrap();
    assert_eq!(*accepted.borrow(), b"inert");
}

#[tokio::test]
async fn contention_preserves_partial_stdin_cursor_and_eof() {
    let (writer, mut reader) = tokio::io::duplex(2);
    let mut owned = Some(writer);
    let (audit, audited) = tokio::sync::oneshot::channel();
    audit.send(()).unwrap();
    let first = std::cell::Cell::new(true);
    let busy = std::cell::Cell::new(true);
    let mut delivery = Box::pin(feed_one_shot(
        &mut owned,
        Some("inert"),
        audited,
        fixture_deadline(),
        || {
            if first.replace(false) || !busy.get() {
                Ok(())
            } else {
                Err(std::io::Error::other(HarnessDenial::Busy))
            }
        },
    ));
    assert!(
        futures::poll!(&mut delivery).is_pending(),
        "busy must suspend the partial write"
    );
    let mut first_bytes = [0; 2];
    reader.read_exact(&mut first_bytes).await.unwrap();
    assert_eq!(&first_bytes, b"in");
    assert!(futures::poll!(std::pin::pin!(reader.read(&mut first_bytes))).is_pending());
    busy.set(false);
    let mut remainder = Vec::new();
    let (delivered, read) = tokio::time::timeout(Duration::from_secs(1), async {
        tokio::join!(delivery, reader.read_to_end(&mut remainder))
    })
    .await
    .unwrap();
    assert!(matches!(delivered.unwrap(), PromptDelivery::StdinConfirmed));
    assert_eq!(read.unwrap(), 3);
    assert_eq!(remainder, b"ert");
    assert!(owned.is_none());
}

#[tokio::test]
async fn contention_then_authority_closure_retains_stdin_without_eof() {
    for terminal in [HarnessDenial::Fenced, HarnessDenial::TimedOut] {
        for capacity in [1, 8] {
            let (writer, mut reader) = tokio::io::duplex(capacity);
            let mut owned = Some(writer);
            let (audit, audited) = tokio::sync::oneshot::channel();
            audit.send(()).unwrap();
            let first = std::cell::Cell::new(true);
            let state = std::cell::Cell::new(HarnessDenial::Busy);
            let mut delivery = Box::pin(feed_one_shot(
                &mut owned,
                Some("inert"),
                audited,
                fixture_deadline(),
                || {
                    if first.replace(false) {
                        Ok(())
                    } else {
                        Err(std::io::Error::other(state.get()))
                    }
                },
            ));
            assert!(
                futures::poll!(&mut delivery).is_pending(),
                "busy must withhold write or EOF"
            );
            state.set(terminal);
            let result = tokio::time::timeout(Duration::from_secs(1), delivery)
                .await
                .unwrap();
            assert!(
                matches!(result, Err(error) if error.downcast_ref::<HarnessDenial>() == Some(&terminal))
            );
            assert!(owned.is_some());
            let mut accepted = vec![0; capacity.min(5)];
            reader.read_exact(&mut accepted).await.unwrap();
            assert_eq!(accepted, b"inert"[..accepted.len()]);
            assert!(
                futures::poll!(std::pin::pin!(reader.read(&mut accepted))).is_pending(),
                "no late bytes or EOF"
            );
        }
    }
}

#[test]
fn artifact_links_and_wide_or_deep_directories_are_bounded() {
    let links = tempfile::tempdir().unwrap();
    for n in 0..MAX_ARTIFACTS + 20 {
        std::os::unix::fs::symlink("missing", links.path().join(n.to_string())).unwrap();
    }
    let result = artifacts(links.path(), &[]);
    let rows = result.as_array().unwrap();
    assert_eq!(rows.len(), MAX_ARTIFACTS + 1);
    assert_eq!(rows.last().unwrap()["truncated"], true);
    assert!(rows[..MAX_ARTIFACTS].iter().all(|r| r["symlink"] == true));

    let wide = tempfile::tempdir().unwrap();
    for n in 0..MAX_ARTIFACT_VISITS + 10 {
        std::fs::create_dir(wide.path().join(n.to_string())).unwrap();
    }
    let result = artifacts(wide.path(), &[]);
    assert_eq!(result.as_array().unwrap().len(), 1);
    assert_eq!(result[0]["truncated"], true);
    assert_eq!(result[0]["visit_limit"], MAX_ARTIFACT_VISITS);

    let deep = tempfile::tempdir().unwrap();
    let mut path = deep.path().to_path_buf();
    for _ in 0..MAX_ARTIFACT_DEPTH + 5 {
        path = path.join("d");
        std::fs::create_dir(&path).unwrap();
    }
    std::fs::write(path.join("outside-depth-budget"), "x").unwrap();
    let result = artifacts(deep.path(), &[]);
    assert_eq!(result.as_array().unwrap().len(), 1);
    assert_eq!(result[0]["truncated"], true);
}
#[test]
fn extracts_json_from_prose_and_fences() {
    assert_eq!(extract_json("{\"a\":1}").unwrap()["a"], 1);
    assert_eq!(
        extract_json("done\n```json\n{\"a\":2}\n```").unwrap()["a"],
        2
    );
    assert_eq!(extract_json("I wrote it. {\"a\":3} bye").unwrap()["a"], 3);
    assert!(extract_json("no object").is_none());
}
#[test]
fn scrubbing_removes_configured_and_token_shaped_secrets() {
    let out = scrub(
        &format!("key=hunter2hunter2 and sk-{} ok", "abc".repeat(12)),
        &["hunter2hunter2".into()],
    );
    assert!(!out.contains("hunter2") && !out.contains("sk-abc") && out.contains("ok"));
}
#[test]
fn profiles_reject_authority_widening() {
    let mut p: RunnerProfile =
        serde_json::from_value(json!({"adapter":"codex","executable":"/bin/true"})).unwrap();
    p.validate("ok").unwrap();
    p.args = vec!["--sandbox".into(), "danger-full-access".into()];
    assert!(p.validate("ok").is_err());
    p.args = vec!["--dangerously-bypass-approvals-and-sandbox".into()];
    assert!(p.validate("ok").is_err());
    p.args = vec![];
    p.executable = "codex".into();
    assert!(p.validate("ok").is_err());
    p.executable = "/bin/true".into();
    p.env.insert("API_TOKEN".into(), "value".into());
    assert!(p.validate("ok").is_err());
}
