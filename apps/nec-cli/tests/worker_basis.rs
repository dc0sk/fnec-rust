// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-504 — the Hallén basis a worker answers in is checked, as its mesh is.
//!
//! A task carries its basis as a string (`"hallen"` is the pulse basis,
//! `"hallen-linear"` the linear one), and a worker's `ok` reply names the basis it
//! solved in (`hallen_basis`, `"pulse"` when absent). The pool refuses a reply in
//! another basis than the task's: that task fails, naming the worker. A worker that
//! predates the field refuses `"hallen-linear"` itself, and its pulse replies, which
//! carry no field, read as `"pulse"` — what it solved.
//!
//! The stand-ins are shell scripts, as in `worker_mesh.rs`; each answers with this
//! build's `mesh`, so the basis check is the one under test.

use base64::Engine;

mod common;

fn task(basis: &str) -> nec_worker::TaskMessage {
    let deck = include_str!("../../../corpus/dipole-freesp-51seg.nec");
    nec_worker::TaskMessage {
        task_id: "t-basis".to_string(),
        deck_hash: "ignored".to_string(),
        deck_b64: base64::engine::general_purpose::STANDARD.encode(deck.as_bytes()),
        solver_config: nec_worker::WorkerSolverConfig {
            basis: basis.to_string(),
            ground_model: "none".to_string(),
            exec: "cpu".to_string(),
        },
        frequency_hz: 14.2e6,
    }
}

/// An `ok` reply on this build's mesh, with `extra` spliced in before the brace.
fn ok_reply(extra: &str) -> String {
    format!(
        "{{\"status\":\"ok\",\"task_id\":\"t-basis\",\"frequency_hz\":14200000.0,\
         \"impedance\":{{\"re_ohm\":78.83,\"im_ohm\":42.44}},\"vswr_50\":1.9,\
         \"feedpoint_current_mag\":0.011,\"feedpoint_current_phase_deg\":-28.3,\
         \"mesh\":\"{}\"{extra}}}",
        nec_worker::MESH
    )
}

/// A stand-in worker: a script that answers every task line with `answer`, a shell
/// `case` body over `$line`.
fn stand_in(name: &str, answer: &str) -> (common::TempDir, nec_worker::WorkerPool) {
    let dir = common::TempDir::new(name);
    let path = dir.join("stand-in-fnec");
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\nwhile read -r line; do\n  case \"$line\" in\n    *shutdown*) exit 0;;\n\
             {answer}\n  esac\ndone\n"
        ),
    )
    .expect("write stand-in");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    // A test thread forking while the script was being written can still hold it
    // open for writing ("Text file busy"); that clears within moments.
    let pool = (0..100)
        .find_map(
            |_| match nec_worker::WorkerPool::new_local(1, path.to_str().expect("utf-8")) {
                Ok(p) => Some(p),
                Err(e) if e.contains("Text file busy") => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    None
                }
                Err(e) => panic!("spawn: {e}"),
            },
        )
        .expect("the stand-in worker spawns");
    (dir, pool)
}

/// Stand-in A, a worker from before the basis field. Its rule is the old worker's
/// line, verbatim from cd698b4 (#199), `nec_worker/src/solve.rs`:
///
/// ```text
/// if basis != "hallen" {
///     "basis '{basis}' not supported in worker; only 'hallen' is implemented"
/// ```
///
/// returned as `unsupported_config`; any `"hallen"` task is answered `ok` with no
/// `hallen_basis` field.
fn old_worker() -> (common::TempDir, nec_worker::WorkerPool) {
    stand_in(
        "worker-basis-old",
        &format!(
            "    *'\"basis\":\"hallen\"'*) echo '{}';;\n    *) echo '{}';;",
            ok_reply(""),
            "{\"status\":\"error\",\"task_id\":\"t-basis\",\"frequency_hz\":14200000.0,\"error_code\":\"unsupported_config\",\
             \"error_message\":\"basis '\"'\"'hallen-linear'\"'\"' not supported in worker; only \
             '\"'\"'hallen'\"'\"' is implemented\"}"
        ),
    )
}

#[test]
fn an_old_worker_refuses_the_linear_basis() {
    let (dir, mut pool) = old_worker();
    // The worker's refusal is that task's result, an `error` reply, not a pool error.
    match pool.dispatch(&task("hallen-linear")) {
        Ok((nec_worker::TaskResult::Error { error_message, .. }, _)) => {
            assert!(
                error_message.contains("not supported in worker"),
                "{error_message}"
            );
        }
        Ok((other, _)) => panic!("an old worker must refuse hallen-linear: {other:?}"),
        Err(e) => assert!(e.contains("not supported in worker"), "{e}"),
    }
    pool.shutdown_all();
    drop(dir);
}

#[test]
fn an_old_workers_pulse_answer_is_accepted() {
    let (dir, mut pool) = old_worker();
    let (result, _) = pool
        .dispatch(&task("hallen"))
        .expect("an old worker's pulse answer is an answer");
    match result {
        nec_worker::TaskResult::Ok { hallen_basis, .. } => assert_eq!(hallen_basis, "pulse"),
        other => panic!("{other:?}"),
    }
    pool.shutdown_all();
    drop(dir);
}

/// Stand-in B: answers `ok`, with no field, to everything — it ignored the basis.
#[test]
fn a_worker_that_ignores_the_basis_fails_its_task() {
    let (dir, mut pool) = stand_in(
        "worker-basis-ignores",
        &format!("    *) echo '{}';;", ok_reply("")),
    );
    let err = pool
        .dispatch(&task("hallen-linear"))
        .expect_err("a pulse answer to a linear task is not an answer");
    assert!(err.contains("answered in the pulse Hallén basis"), "{err}");
    assert_eq!(pool.len(), 1, "the worker stays: the task failed");
    pool.shutdown_all();
    drop(dir);
}

/// Stand-in C: claims the linear basis for a pulse task.
#[test]
fn a_worker_that_claims_linear_for_pulse_fails() {
    let (dir, mut pool) = stand_in(
        "worker-basis-claims-linear",
        &format!(
            "    *) echo '{}';;",
            ok_reply(",\"hallen_basis\":\"linear\"")
        ),
    );
    let err = pool
        .dispatch(&task("hallen"))
        .expect_err("a linear answer to a pulse task is not an answer");
    assert!(
        err.contains("answered in the linear Hallén basis and pulse was asked for"),
        "{err}"
    );
    pool.shutdown_all();
    drop(dir);
}

/// FND-526: the pool holds a reply's ground against the task's, as it does the basis. A
/// worker that ignored the request, or solved another ground than asked for, fails its task;
/// a reply without the field is an old worker's, which knows the reflection coefficient only.
#[test]
fn a_reply_over_another_ground_than_asked_for_fails_its_task() {
    for (asked, reply, answers) in [
        ("none", "", true),
        ("none", "rcm", true),
        ("rcm", "rcm", true),
        ("none", "none", true),
        ("none", "sommerfeld-applied", false),
        ("rcm", "sommerfeld-applied", false),
        ("sommerfeld", "", false),
        ("sommerfeld", "rcm", false),
        ("sommerfeld", "none", true),
        ("sommerfeld", "sommerfeld-applied", true),
        ("sommerfeld", "sommerfeld-declined-resolution", true),
        ("sommerfeld", "norton", false),
    ] {
        let field = match reply {
            "" => String::new(),
            g => format!(",\"ground_solved\":\"{g}\""),
        };
        let (dir, mut pool) = stand_in(
            "worker-ground",
            &format!("    *) echo '{}';;", ok_reply(&field)),
        );
        let mut t = task("hallen");
        t.solver_config.ground_model = asked.to_string();
        let got = pool.dispatch(&t);
        assert_eq!(got.is_ok(), answers, "{asked} answered {reply:?}: {got:?}");
        if let Err(e) = got {
            assert!(e.contains("solved the ground as"), "{e}");
        }
        pool.shutdown_all();
        drop(dir);
    }
}
