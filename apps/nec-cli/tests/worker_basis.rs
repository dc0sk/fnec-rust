// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-504 — the Hallén basis a worker answers in is checked, as its mesh is.
//!
//! A task carries its basis as a string (`"hallen"` is the pulse basis,
//! `"hallen-linear"` the linear one), and a worker's `ok` reply names the basis it
//! solved in (`hallen_basis`, `"pulse"` when absent). The pool refuses a reply in
//! another basis than the task's and removes the worker (FND-566). A worker that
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

/// Dispatch `t` to a pool of one worker of another version: it is removed (FND-566), the
/// task says that none is left, and what the pool noted of the worker is returned.
fn removed(pool: &mut nec_worker::WorkerPool, t: &nec_worker::TaskMessage) -> String {
    let err = pool.dispatch(t).expect_err("no answer to this task");
    assert!(
        err.starts_with("no worker left (of another version of fnec, see the warnings: "),
        "{err}"
    );
    assert_eq!(pool.len(), 0);
    let [(label, why)] = pool.other_versions() else {
        panic!("{:?}", pool.other_versions());
    };
    assert!(err.contains(label.as_str()), "{err}");
    why.clone()
}

#[test]
fn an_old_worker_refuses_the_linear_basis() {
    let (dir, mut pool) = old_worker();
    // It refuses the request and not the deck, so it would refuse every task.
    let err = removed(&mut pool, &task("hallen-linear"));
    assert!(err.contains("not supported in worker"), "{err}");
    assert!(
        err.contains("install the same fnec on it, or use --hallen-basis pulse"),
        "{err}"
    );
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
    let err = removed(&mut pool, &task("hallen-linear"));
    assert!(err.contains("answered in the pulse Hallén basis"), "{err}");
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
    let err = removed(&mut pool, &task("hallen"));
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
        if answers {
            let got = pool.dispatch(&t);
            assert!(got.is_ok(), "{asked} answered {reply:?}: {got:?}");
        } else {
            let e = removed(&mut pool, &t);
            assert!(e.contains("solved the ground as"), "{asked} {reply}: {e}");
        }
        pool.shutdown_all();
        drop(dir);
    }
}

/// FND-566: three workers that refuse the linear basis beside one that solves it. The old
/// ones refuse at once and took most of the queue; now each is removed at its first task,
/// which goes on to the next with no strike against it (`MAX_DIED_HOLDING` is two).
#[test]
fn old_workers_leave_their_tasks_to_one_that_can_solve_them() {
    let good = ok_reply(",\"hallen_basis\":\"linear\"");
    let refusal = "{\"status\":\"error\",\"task_id\":\"t-basis\",\"frequency_hz\":14200000.0,\
        \"error_code\":\"unsupported_config\",\"error_message\":\"unsupported config: basis \
        '\"'\"'hallen-linear'\"'\"' not supported in worker; only hallen is implemented\"}";
    for batch in [true, false] {
        let dir = common::TempDir::new("worker-old-and-new");
        // Which of the four it is, a worker claims at its first task: by a file the shell
        // itself creates or finds (`set -C`). `mkdir` let several win on Ubuntu 26.04.
        let claim = dir.join("claim").display().to_string();
        let answer = format!(
            "    *) if [ -z \"$me\" ]; then me=new; for k in a b c; do\n\
             if (set -C; : > '{claim}'$k) 2>/dev/null; then me=old; break; fi; done; fi\n\
             if [ $me = old ]; then echo '{refusal}'; else sleep 0.02; echo '{good}'; fi;;"
        );
        let (scripts, one) = stand_in("worker-old-and-new-script", &answer);
        one.shutdown_all();
        let path = scripts.join("stand-in-fnec");
        let mut pool = nec_worker::WorkerPool::new_local(4, path.to_str().expect("utf-8"))
            .expect("the stand-in workers spawn");
        let n = if batch { 12 } else { 1 };
        let tasks: Vec<_> = (0..n).map(|_| task("hallen-linear")).collect();
        let got = if batch {
            pool.dispatch_batch(&tasks)
        } else {
            vec![pool.dispatch(&tasks[0])]
        };
        for g in &got {
            assert!(
                matches!(g, Ok((nec_worker::TaskResult::Ok { .. }, _))),
                "{g:?}"
            );
        }
        assert_eq!(pool.other_versions().len(), 3);
        assert_eq!(pool.len(), 1, "the one that solves stays");
        pool.shutdown_all();
    }
}

/// The task an old worker refused has no strike against it: it outlives one worker that dies
/// holding it, as `MAX_DIED_HOLDING` allows. Three tasks, one a worker: the first refuses,
/// the other two solve one, and the first asked for the refused one dies.
#[test]
fn a_refused_task_outlives_a_worker_that_dies_holding_it() {
    let good = ok_reply(",\"hallen_basis\":\"linear\"");
    let refusal = "{\"status\":\"error\",\"task_id\":\"t-basis\",\"frequency_hz\":14200000.0,\
        \"error_code\":\"unsupported_config\",\"error_message\":\"unsupported config: basis \
        '\"'\"'hallen-linear'\"'\"' not supported in worker; only hallen is implemented\"}";
    let dir = common::TempDir::new("worker-old-and-dying");
    let claim = dir.join("claim").display().to_string();
    let answer = format!(
        "    *) if [ -n \"$me\" ]; then (set -C; : > '{claim}'d) 2>/dev/null && exit 1; echo '{good}';\n\
         elif (set -C; : > '{claim}'o) 2>/dev/null; then echo '{refusal}';\n\
         else me=new; sleep 0.2; echo '{good}'; fi;;"
    );
    let (scripts, one) = stand_in("worker-old-and-dying-script", &answer);
    one.shutdown_all();
    let path = scripts.join("stand-in-fnec");
    let mut pool = nec_worker::WorkerPool::new_local(3, path.to_str().expect("utf-8"))
        .expect("the stand-in workers spawn");
    let tasks: Vec<_> = (0..3).map(|_| task("hallen-linear")).collect();
    for g in pool.dispatch_batch(&tasks) {
        assert!(
            matches!(g, Ok((nec_worker::TaskResult::Ok { .. }, _))),
            "{g:?}"
        );
    }
    assert!(dir.join("claimd").exists(), "one died holding a task");
    assert_eq!((pool.len(), pool.other_versions().len()), (1, 1));
    pool.shutdown_all();
}

/// A refusal of the deck is that task's result, and the worker stays.
#[test]
fn a_worker_that_refuses_a_deck_stays() {
    let (dir, mut pool) = stand_in(
        "worker-refuses-deck",
        "    *) echo '{\"status\":\"error\",\"task_id\":\"t-basis\",\"frequency_hz\":14200000.0,\
         \"error_code\":\"unsupported_config\",\"error_message\":\"unsupported config: a deck of \
         which basis hallen-linear is not supported in worker\"}';;",
    );
    let got = pool.dispatch(&task("hallen-linear"));
    assert!(
        matches!(&got, Ok((nec_worker::TaskResult::Error { .. }, _))),
        "{got:?}"
    );
    assert_eq!((pool.len(), pool.other_versions().len()), (1, 0));
    pool.shutdown_all();
    drop(dir);
}
