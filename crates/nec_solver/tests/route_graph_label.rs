// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! FND-363 — `HallenRoute::graph` says the solve that RAN was the section graph.
//!
//! `hallen_route(..).graph` is assigned from `takes_graph`, so asserting the two
//! equal asks nothing. What is asked here is what the solve did: a section-graph
//! solve computes no residual (`residual: None`, FND-306), a path-basis or plain
//! solve does. Over every free-space corpus deck with a voltage source, the route's
//! `graph` flag must equal "the solve returned no residual", and `graph` must
//! imply `paths`.

use nec_solver::{
    assemble_z_matrix_with_ground, build_geometry, ground_model_from_deck, hallen_route,
    solve_hallen_routed, HallenDrive,
};

fn corpus_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .join("corpus")
}

#[test]
fn a_graph_route_is_a_solve_that_computed_no_residual() {
    let (mut graph, mut path_or_plain, mut paths_not_graph) = (0, 0, 0);
    let mut seen = Vec::new();
    for entry in std::fs::read_dir(corpus_dir()).expect("corpus/ is readable") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|s| s.to_str()) != Some("nec") {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(&path) else {
            continue;
        };
        // A deck that does not parse or build is another fixture's business.
        let Ok(parsed) = nec_parser::parse(&src) else {
            continue;
        };
        let deck = parsed.deck;
        let Ok(segs) = build_geometry(&deck) else {
            continue;
        };
        // Free space and a voltage drive only: over PEC ground the image problem
        // computes no residual on any route, and the other drives take their own.
        let ground = ground_model_from_deck(&deck);
        if !matches!(ground, nec_solver::GroundModel::FreeSpace) {
            continue;
        }
        let route = hallen_route(&deck, &segs);
        if route.drive != HallenDrive::DeltaGap || route.unsupported_topology {
            continue;
        }
        let Some(freq) = nec_solver::frequencies_hz(&deck).first().copied() else {
            continue;
        };
        if nec_solver::validate::pre_solve_error(&deck, &segs, &ground).is_some() {
            continue;
        }
        let mut z = assemble_z_matrix_with_ground(&segs, freq, &ground);
        let loads = nec_solver::build_deck_stamps(&deck, &segs, freq).diagonal;
        let Ok(routed) = solve_hallen_routed(
            &deck,
            &segs,
            &mut z,
            freq,
            &loads,
            nec_solver::HallenBasis::Pulse,
        ) else {
            continue;
        };
        let name = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        assert!(
            !route.graph || route.paths,
            "{name}: a graph solve is a path-basis solve for the device and the sinusoidal fallback"
        );
        assert_eq!(
            route.graph,
            routed.residual.is_none(),
            "{name}: the route says graph={} but the solve returned residual {:?}",
            route.graph,
            routed.residual
        );
        seen.push(name);
        if route.graph {
            graph += 1;
        } else {
            path_or_plain += 1;
            if route.paths {
                paths_not_graph += 1;
            }
        }
    }
    // Not vacuous: the corpus holds decks of each kind.
    assert!(graph >= 1, "no corpus deck takes the graph ({seen:?})");
    assert!(path_or_plain >= 1, "no corpus deck takes the plain basis");
    assert!(
        paths_not_graph >= 1,
        "no corpus deck takes the path basis without the graph"
    );
}
