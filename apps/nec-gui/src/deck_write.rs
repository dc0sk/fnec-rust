// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)

//! NEC deck **writer** (GUI-CHK-007).
//!
//! The workspace has a parser (`nec_parser`) but no serializer — the visual
//! editors need to turn an edited [`NecDeck`] back into deck text to preview and
//! save it. This module is that missing half: [`write_deck`] renders a deck to a
//! canonical NEC card stream.
//!
//! **Correctness oracle:** the writer is exact iff `parse(write_deck(&d)).deck`
//! equals `d` for every deck the parser accepts. That round-trip is unit-tested
//! here against the whole `corpus/` set, so any card whose written form the
//! parser would read back differently is a test failure, not a silent drift.
//!
//! Float fields are emitted with Rust's default `f64` `Display`, which is the
//! shortest decimal string that round-trips to the same bits — so coordinates
//! and radii survive parse→write→parse unchanged.

use nec_model::card::{Card, NearFieldCard};
use nec_model::deck::NecDeck;

/// Serialize a whole deck to NEC card text (one card per line, `\n`-terminated).
///
/// The output re-parses (via `nec_parser::parse`) to a deck equal to the input
/// for any parser-accepted deck; see the module-level round-trip tests.
pub fn write_deck(deck: &NecDeck) -> String {
    let mut out = String::new();
    for card in &deck.cards {
        out.push_str(&write_card(card));
        out.push('\n');
    }
    out
}

/// Serialize a single card to its NEC line (no trailing newline).
pub fn write_card(card: &Card) -> String {
    match card {
        // Comments: we cannot tell an original `CE` from a `CM` after parsing
        // (both become `Card::Comment`), so every comment is written as `CM`.
        // The parser reads it straight back, so the round-trip is exact.
        Card::Comment(c) => join(&["CM".into(), c.text.clone()]),
        Card::Gw(c) => join(&[
            "GW".into(),
            u(c.tag),
            u(c.segments),
            f(c.start[0]),
            f(c.start[1]),
            f(c.start[2]),
            f(c.end[0]),
            f(c.end[1]),
            f(c.end[2]),
            f(c.radius),
        ]),
        Card::Gm(c) => join(&[
            "GM".into(),
            u(c.tag_increment),
            u(c.repeat_count),
            f(c.rot_x_deg),
            f(c.rot_y_deg),
            f(c.rot_z_deg),
            f(c.translate_x),
            f(c.translate_y),
            f(c.translate_z),
            u(c.start_tag),
        ]),
        Card::Gr(c) => join(&["GR".into(), u(c.tag_increment), u(c.occurrences)]),
        Card::Gs(c) => join(&["GS".into(), "0".into(), "0".into(), f(c.scale)]),
        Card::Ga(c) => join(&[
            "GA".into(),
            u(c.tag),
            u(c.segments),
            f(c.arc_radius),
            f(c.ang1_deg),
            f(c.ang2_deg),
            f(c.radius),
        ]),
        Card::Gh(c) => join(&[
            "GH".into(),
            u(c.tag),
            u(c.segments),
            f(c.turn_spacing),
            f(c.length),
            f(c.a1),
            f(c.b1),
            f(c.a2),
            f(c.b2),
            f(c.radius),
        ]),
        Card::Gc(c) => join(&[
            "GC".into(),
            "0".into(),
            "0".into(),
            f(c.length_ratio),
            f(c.radius_start),
            f(c.radius_end),
        ]),
        Card::Gx(c) => join(&[
            "GX".into(),
            u(c.tag_increment),
            format!("{}{}{}", u8::from(c.x), u8::from(c.y), u8::from(c.z)),
        ]),
        Card::Ge(c) => join(&["GE".into(), i(c.ground_reflection_flag)]),
        Card::Gn(c) => {
            // NEC-2's positional `GN I1 NRADL I3 I4 EPSE SIG F3 F4 F5 F6`, trailing
            // zero fields dropped (the parser reads a missing field as zero), so a
            // bare `GN 1` stays bare.
            // A finite ground with no medium is average ground, as the solve reads
            // it (a parsed card carries it already, FND-338); over a perfect ground
            // or free space there is none to write.
            let (default_eps, default_sigma) = if matches!(c.ground_type, 0 | 2) {
                (
                    nec_model::card::AVERAGE_GROUND_EPS_R,
                    nec_model::card::AVERAGE_GROUND_SIGMA,
                )
            } else {
                (0.0, 0.0)
            };
            let (f3, f4, f5, f6) = match (c.screen, c.medium2) {
                (Some((r, a)), _) => (r, a, 0.0, 0.0),
                (None, Some([a, b, c, d])) => (a, b, c, d),
                (None, None) => (0.0, 0.0, 0.0, 0.0),
            };
            trim_floats(
                vec![
                    "GN".into(),
                    i(c.ground_type),
                    i(c.radials),
                    "0".into(),
                    "0".into(),
                    f(c.eps_r.unwrap_or(default_eps)),
                    f(c.sigma.unwrap_or(default_sigma)),
                    f(f3),
                    f(f4),
                    f(f5),
                    f(f6),
                ],
                2,
            )
        }
        Card::Ld(c) => trim_floats(
            vec![
                "LD".into(),
                i(c.load_type),
                u(c.tag),
                u(c.seg_first),
                u(c.seg_last),
                f(c.f1),
                f(c.f2),
                f(c.f3),
            ],
            5, // keep mnemonic + 4 required integer fields
        ),
        Card::Tl(c) => join(&[
            "TL".into(),
            u(c.tag1),
            u(c.segment1),
            u(c.tag2),
            u(c.segment2),
            // Always with a decimal point: a bare small integer Z0 followed by a
            // length of exactly 0 or 1 is the shape of fnec's retired TL layout,
            // which the parser refuses (FND-111).
            f_dec(c.z0),
            f_dec(c.length),
            f(c.shunt1.0),
            f(c.shunt1.1),
            f(c.shunt2.0),
            f(c.shunt2.1),
            f(c.velocity_factor),
            f(c.loss_db),
        ]),
        Card::Pt(c) => join(&[
            "PT".into(),
            i(c.mode),
            u(c.tag),
            u(c.seg_first),
            u(c.seg_last),
        ]),
        Card::Nt(c) => join(&[
            "NT".into(),
            u(c.tag1),
            u(c.segment1),
            u(c.tag2),
            u(c.segment2),
            f(c.y11.0),
            f(c.y11.1),
            f(c.y12.0),
            f(c.y12.1),
            f(c.y22.0),
            f(c.y22.1),
        ]),
        Card::Ex(c) => trim_floats(
            vec![
                "EX".into(),
                u(c.excitation_type),
                u(c.tag),
                u(c.segment),
                u(c.i4),
                f(c.voltage_real),
                f(c.voltage_imag),
                f(c.polarization_deg),
                f(c.theta_inc),
                f(c.phi_inc),
                f(c.polarization_ratio),
            ],
            5, // keep mnemonic + 4 required integer fields
        ),
        // NEC-2's canonical `FR I1 I2 I3 I4 F1 F2`: the frequency is F1, the
        // fifth field. The old 4-field shorthand this wrote is refused (FND-287).
        Card::Fr(c) => join(&[
            "FR".into(),
            u(c.step_type),
            u(c.steps),
            "0".into(),
            "0".into(),
            f(c.frequency_mhz),
            f(c.step_mhz),
        ]),
        Card::Rp(c) => {
            // XNDA as nec2c splits it (FND-298): N (hundreds) = normalize, 5 for
            // the total gain fnec normalizes; D (tens) = directive gain; A
            // (units) = average power gain.
            let xnda = u32::from(c.normalize) * 500
                + u32::from(c.directive_gain) * 10
                + u32::from(c.avg_power_gain);
            join(&[
                "RP".into(),
                u(c.mode),
                u(c.n_theta),
                u(c.n_phi),
                u(xnda),
                f(c.theta0),
                f(c.phi0),
                f(c.d_theta),
                f(c.d_phi),
            ])
        }
        Card::Ne(c) => write_near("NE", c),
        Card::Nh(c) => write_near("NH", c),
        Card::En(_) => "EN".to_string(),
    }
}

/// NE/NH share an identical 10-field layout.
fn write_near(mnemonic: &str, c: &NearFieldCard) -> String {
    join(&[
        mnemonic.to_string(),
        u(c.coord_type),
        u(c.nx),
        u(c.ny),
        u(c.nz),
        f(c.x0),
        f(c.y0),
        f(c.z0),
        f(c.dx),
        f(c.dy),
        f(c.dz),
    ])
}

// ── field formatting ─────────────────────────────────────────────────────────

fn u(v: u32) -> String {
    v.to_string()
}

fn i(v: i32) -> String {
    v.to_string()
}

/// Format a float with the shortest round-tripping decimal (Rust default), but
/// render integral values without a trailing `.0` so `14` stays `14`, not `14`
/// vs `14.0` churn (both parse identically, this is purely cosmetic).
fn f(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// [`f`], but never without a decimal point (`10` → `10.0`).
fn f_dec(v: f64) -> String {
    let s = f(v);
    if s.contains(['.', 'e', 'E', 'N', 'i']) {
        s
    } else {
        format!("{s}.0")
    }
}

fn join(fields: &[String]) -> String {
    fields
        .iter()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Join, then drop trailing fields that are the float literal `0` down to a
/// minimum length. Used for EX/LD, whose trailing floats default to 0.0 in the
/// parser, so omitting them round-trips while keeping the line uncluttered.
fn trim_floats(mut fields: Vec<String>, min_len: usize) -> String {
    while fields.len() > min_len && fields.last().map(String::as_str) == Some("0") {
        fields.pop();
    }
    join(&fields)
}

/// Write deck text to `path` so that an interrupted save never leaves a partial
/// deck behind (FND-152).
///
/// `std::fs::write` truncates the file first, so a crash, a full disk or a killed
/// process mid-save left a truncated deck where a complete one was. This writes
/// a temporary file beside the target, syncs it, and renames it over the target
/// — the rename is atomic on one filesystem, so a reader sees the old deck or
/// the new one and nothing in between.
///
/// The failure modes the plain write did not have are handled rather than
/// traded in: the temp file lives in the target's own directory (a rename across
/// filesystems is not atomic, and fails); an existing target's permissions are
/// copied to the replacement; a symlinked target is written through to the file
/// it names, not replaced by a regular file; and the temp file is removed on
/// every error path.
pub fn save_deck_file(path: &std::path::Path, text: &str) -> Result<(), String> {
    use std::io::Write;

    let target = match std::fs::canonicalize(path) {
        Ok(real) => real,
        // A new file: nothing to resolve, write where asked.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => path.to_path_buf(),
        Err(e) => return Err(format!("cannot resolve '{}': {e}", path.display())),
    };
    let dir = match target.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let name = target
        .file_name()
        .ok_or_else(|| format!("'{}' names no file", path.display()))?;
    let tmp = dir.join(format!(
        ".{}.fnec-save-{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));

    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        if let Ok(meta) = std::fs::metadata(&target) {
            std::fs::set_permissions(&tmp, meta.permissions())?;
        }
        std::fs::rename(&tmp, &target)
    })();
    result.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot save '{}': {e}", path.display())
    })
}

#[cfg(test)]
mod tests {

    fn scratch(name: &str) -> std::path::PathBuf {
        // A few bytes, removed by each test; `CARGO_TARGET_TMPDIR` exists only
        // for integration tests.
        let dir =
            std::env::temp_dir().join(format!("fnec-deck-save-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn leftovers(dir: &std::path::Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect()
    }

    /// FND-338: a finite `GN` carrying no medium (a hand-built card; the parser
    /// writes one onto every card it reads) is written as the average ground the
    /// solve reads it as, not as `0 0`, which would read back as a default with a
    /// warning each time. A perfect ground has none to write.
    #[test]
    fn a_finite_ground_without_a_medium_is_written_as_average_ground() {
        use nec_model::card::{Card, GnCard};
        let gn = |ground_type| {
            write_card(&Card::Gn(GnCard {
                ground_type,
                eps_r: None,
                sigma: None,
                radials: 0,
                screen: None,
                medium2: None,
            }))
        };
        assert_eq!(gn(0), "GN 0 0 0 0 13 0.005");
        assert_eq!(gn(2), "GN 2 0 0 0 13 0.005");
        assert_eq!(gn(1), "GN 1");
    }

    /// FND-152: the save replaces the deck whole, keeps its permissions, and
    /// leaves no temporary file behind.
    #[test]
    fn a_save_replaces_the_deck_and_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("replace");
        let deck = dir.join("a.nec");
        std::fs::write(&deck, "old\n").unwrap();
        std::fs::set_permissions(&deck, std::fs::Permissions::from_mode(0o600)).unwrap();
        save_deck_file(&deck, "new\n").unwrap();
        assert_eq!(std::fs::read_to_string(&deck).unwrap(), "new\n");
        let mode = std::fs::metadata(&deck).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert!(leftovers(&dir).is_empty(), "{:?}", leftovers(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A symlinked deck is written through: the link stays a link.
    #[test]
    fn a_save_through_a_symlink_updates_the_file_it_names() {
        let dir = scratch("symlink");
        let real = dir.join("real.nec");
        let link = dir.join("link.nec");
        std::fs::write(&real, "old\n").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        save_deck_file(&link, "new\n").unwrap();
        assert!(std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A save that cannot complete leaves the existing target untouched and no
    /// temporary file: the rename onto a directory fails after the temp file
    /// was written.
    #[test]
    fn a_failed_save_leaves_the_target_and_no_temp_file() {
        let dir = scratch("fail");
        let target = dir.join("is-a-dir.nec");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("keep"), "x").unwrap();
        assert!(save_deck_file(&target, "new\n").is_err());
        assert_eq!(std::fs::read_to_string(target.join("keep")).unwrap(), "x");
        assert!(leftovers(&dir).is_empty(), "{:?}", leftovers(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }
    use super::*;
    use nec_parser::parse;
    use std::fs;
    use std::path::PathBuf;

    fn corpus_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
    }

    /// The core oracle: for every corpus deck the parser accepts, parsing the
    /// writer's output reproduces the original card list exactly.
    #[test]
    fn corpus_round_trips_parse_write_parse() {
        let dir = corpus_dir();
        let mut checked = 0usize;
        for entry in fs::read_dir(&dir).expect("read corpus dir") {
            let path = entry.expect("dir entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("nec") {
                continue;
            }
            let text = fs::read_to_string(&path).expect("read deck");
            // Only decks the parser fully accepts (no ignored cards) are a fair
            // oracle — an ignored card is dropped on the way in and can't be
            // reproduced. All current corpus decks parse cleanly.
            let Ok(first) = parse(&text) else { continue };
            if !first.warnings.is_empty() {
                continue;
            }
            let written = write_deck(&first.deck);
            let second = parse(&written)
                .unwrap_or_else(|e| panic!("re-parse of written {} failed: {e}", path.display()));
            assert_eq!(
                first.deck.cards,
                second.deck.cards,
                "round-trip mismatch for {}\n--- written ---\n{written}",
                path.display()
            );
            checked += 1;
        }
        assert!(
            checked > 20,
            "expected many corpus decks, checked {checked}"
        );
    }

    #[test]
    fn gw_line_is_canonical() {
        let deck = parse("GW 1 51 0 0 -5.232 0 0 5.232 0.001\nGE 0\nEN\n")
            .unwrap()
            .deck;
        let s = write_card(&deck.cards[0]);
        assert_eq!(s, "GW 1 51 0 0 -5.232 0 0 5.232 0.001");
    }

    #[test]
    fn gn_bare_vs_medium() {
        let bare = parse("GN 1\nEN\n").unwrap().deck;
        assert_eq!(write_card(&bare.cards[0]), "GN 1");
        let med = parse("GN 2 0 0 0 13 0.005\nEN\n").unwrap().deck;
        assert_eq!(write_card(&med.cards[0]), "GN 2 0 0 0 13 0.005");
    }

    #[test]
    fn ex_trims_trailing_zero_floats() {
        let deck = parse("EX 0 1 26 0 1.0 0.0\nEN\n").unwrap().deck;
        // vr=1 kept, everything after is zero and dropped; the 4 integer fields stay.
        assert_eq!(write_card(&deck.cards[0]), "EX 0 1 26 0 1");
    }

    /// A 10 Ω, 1 m line written with bare integers would read back as fnec's
    /// retired TL layout and be refused; the writer must not produce that shape.
    #[test]
    fn a_small_integer_tl_round_trips() {
        let deck = "CE\nGW 1 21 0 0 -5 0 0 5 .001\nGW 2 21 1 0 -5 1 0 5 .001\nGE\nTL 1 11 2 11 10.0 1.0\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
        let first = parse(deck).expect("parses");
        let again = parse(&write_deck(&first.deck)).expect("written deck parses");
        assert_eq!(first.deck.cards, again.deck.cards);
    }

    /// FND-287: the writer emits NEC-2's canonical six-field FR, which nec2c
    /// reads; the 4-field shorthand it wrote is now refused by the parser.
    #[test]
    fn fr_canonical_form_round_trips_frequency() {
        let deck = parse("FR 0 1 0 0 14.2 0\nEN\n").unwrap().deck;
        let s = write_card(&deck.cards[0]);
        assert_eq!(s, "FR 0 1 0 0 14.2 0");
        // and it reads back to the same frequency
        let re = parse(&format!("{s}\nEN\n")).unwrap().deck;
        assert_eq!(re.cards[0], deck.cards[0]);
    }

    #[test]
    fn near_field_ne_nh_round_trip() {
        // No corpus deck exercises NE/NH, so the corpus oracle can't cover
        // write_near; round-trip both card kinds directly.
        let deck = parse(
            "GW 1 11 0 0 -2.5 0 0 2.5 0.001\n\
             GE 0\n\
             NE 0 5 1 5 -1 0 -1 0.5 0 0.5\n\
             NH 1 3 3 3 0.1 0.2 0.3 0.4 0.5 0.6\n\
             EN\n",
        )
        .unwrap()
        .deck;
        let reparsed = parse(&write_deck(&deck)).unwrap().deck;
        assert_eq!(deck.cards, reparsed.cards);
        // And both mnemonics survive as themselves (NE ≠ NH).
        let written = write_deck(&deck);
        assert!(written.contains("\nNE "));
        assert!(written.contains("\nNH "));
    }

    #[test]
    fn rp_encodes_normalize_and_avg_power() {
        let deck = parse("RP 0 37 1 1001 0 0 5 0\nEN\n").unwrap().deck;
        let s = write_card(&deck.cards[0]);
        let re = parse(&format!("{s}\nEN\n")).unwrap().deck;
        assert_eq!(re.cards[0], deck.cards[0]);
    }

    /// FND-298: the writer encodes XNDA as nec2c splits it — N (hundreds) for
    /// normalize, D (tens) for directive gain, A (units) — where it wrote the
    /// thousands digit, which nec2c reads as column labels.
    #[test]
    fn rp_writes_xnda_digits_as_nec2c_reads_them() {
        let deck = parse("RP 0 37 1 0511 0 0 5 0\nEN\n").unwrap().deck;
        let s = write_card(&deck.cards[0]);
        assert_eq!(s, "RP 0 37 1 511 0 0 5 0");
        let re = parse(&format!("{s}\nEN\n")).unwrap().deck;
        assert_eq!(re.cards[0], deck.cards[0]);
    }

    /// GN, NT and PT are written in NEC-2's positional layout and read back as
    /// the same card, the fields nec2c ignores included.
    #[test]
    fn gn_nt_and_pt_round_trip_by_position() {
        let deck = "CE\nGW 1 21 0 0 -5 0 0 5 .001\nGW 2 21 1 0 -5 1 0 5 .001\nGE 0\n\
                    GN 1 16 0 0 0 0 20 0.001\nNT 1 11 2 11 0 -0.002 0 0.004 0 -0.002\n\
                    PT 0 2 1 3\nEX 0 1 11 0 1 0\nFR 0 1 0 0 14.2 0\nEN\n";
        let first = parse(deck).expect("parses");
        let again = parse(&write_deck(&first.deck)).expect("written deck parses");
        assert_eq!(first.deck.cards, again.deck.cards);
        let medium = parse("GN 0 0 0 0 13 0.005 20 0.001 5 2\nEN\n")
            .unwrap()
            .deck;
        assert_eq!(
            write_card(&medium.cards[0]),
            "GN 0 0 0 0 13 0.005 20 0.001 5 2"
        );
    }
}
