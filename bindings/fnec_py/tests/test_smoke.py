# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Smoke tests for fnec_py Python bindings (PH4-CHK-004)."""

import json
import os
import warnings

import fnec_py
import pytest

# A minimal half-wave dipole at 14 MHz, 51 segments.
DIPOLE_14MHZ = """\
CM Test dipole 14 MHz
CE
GW 1 51 0.0 0.0 -5.0 0.0 0.0 5.0 0.001
GE 0
EX 0 1 26 0 1.0 0.0
FR 0 1 0 0 14.0 0.0
EN
"""

SWEEP_3FREQ = """\
CM Sweep dipole 14-16 MHz
CE
GW 1 51 0.0 0.0 -5.0 0.0 0.0 5.0 0.001
GE 0
EX 0 1 26 0 1.0 0.0
FR 0 3 0 0 14.0 1.0
EN
"""


def test_import():
    """Module can be imported."""
    assert hasattr(fnec_py, "solve_deck_str")
    assert hasattr(fnec_py, "sweep_deck_str")
    assert hasattr(fnec_py, "solve_currents_deck_str")


def test_solve_deck_str_returns_dict():
    """solve_deck_str returns a dict with required keys."""
    result = fnec_py.solve_deck_str(DIPOLE_14MHZ)
    assert isinstance(result, dict), f"expected dict, got {type(result)}"
    for key in ("freq_mhz", "tag", "seg", "z_re", "z_im", "z_abs", "z_arg_deg"):
        assert key in result, f"missing key '{key}' in result: {result}"


def test_solve_deck_str_frequency():
    """freq_mhz matches the FR card."""
    result = fnec_py.solve_deck_str(DIPOLE_14MHZ)
    assert abs(result["freq_mhz"] - 14.0) < 1e-6, f"unexpected freq_mhz: {result['freq_mhz']}"


def test_solve_deck_str_impedance_is_real_positive():
    """Near-resonant dipole resistance is positive."""
    result = fnec_py.solve_deck_str(DIPOLE_14MHZ)
    assert result["z_re"] > 0.0, f"z_re should be positive, got {result['z_re']}"
    assert result["z_abs"] > 0.0, f"z_abs should be positive, got {result['z_abs']}"


def test_sweep_deck_str_returns_list():
    """sweep_deck_str returns a list of dicts."""
    results = fnec_py.sweep_deck_str(SWEEP_3FREQ)
    assert isinstance(results, list), f"expected list, got {type(results)}"
    assert len(results) == 3, f"expected 3 records, got {len(results)}"
    for rec in results:
        assert isinstance(rec, dict)
        for key in ("freq_mhz", "tag", "seg", "z_re", "z_im", "z_abs", "z_arg_deg"):
            assert key in rec, f"missing key '{key}' in record: {rec}"


def test_sweep_frequencies_ascending():
    """Frequencies in sweep result are ascending."""
    results = fnec_py.sweep_deck_str(SWEEP_3FREQ)
    freqs = [r["freq_mhz"] for r in results]
    assert freqs == sorted(freqs), f"frequencies not ascending: {freqs}"


def test_invalid_deck_raises_runtime_error():
    """A malformed deck string raises RuntimeError."""
    with pytest.raises(RuntimeError):
        fnec_py.solve_deck_str("NOT A VALID DECK\n")


def test_corpus_dipole_freesp():
    """Solve the corpus free-space dipole and check impedance is in a plausible range."""
    corpus_root = os.path.join(
        os.path.dirname(__file__), "..", "..", "..", "corpus"
    )
    deck_path = os.path.join(corpus_root, "dipole-freesp-51seg.nec")
    with open(deck_path) as f:
        deck = f.read()
    result = fnec_py.solve_deck_str(deck)
    # Free-space half-wave dipole impedance: ~73 + 42j Ω at resonance.
    # Allow generous tolerance for different frequencies.
    assert 10.0 < result["z_re"] < 1000.0, f"implausible z_re: {result['z_re']}"
    assert result["z_abs"] > 0.0


# --- pre-solve validation parity with the CLI (review-260719 FIND-004) -------

# Two wires crossing at mid-span, neither meeting the other at an endpoint.
CROSSING_WIRES = """\
GW 1 11 -5 0 0 5 0 0 0.001
GW 2 11 0 -5 0 0 5 0 0.001
GE
EX 0 1 6 0 1.0 0.0
FR 0 1 0 0 14.2 0.0
EN
"""

# A vertical wire whose base sits on an active (PEC) ground plane.
# A wire lying IN the PEC ground plane — still refused. (This was a vertical wire
# standing on the plane until FND-082 made that solvable by images.)
BURIED_OVER_PEC = """GW 1 21 -5 0 0 5 0 0 0.001
GE 1
GN 1
EX 0 1 11 0 1.0 0.0
FR 0 1 0 0 14.2 0.0
EN
"""

# A half-wave dipole 0.05 lambda over average ground — solvable, but only
# approximately, so it must warn.
LOW_OVER_GROUND = """\
GW 1 21 -5.278 0 1.056 5.278 0 1.056 0.001
GE 1
GN 2 0 0 0 13 0.005
EX 0 1 11 0 1.0 0.0
FR 0 1 0 0 14.2 0.0
EN
"""

# Three wires meeting at the origin, one of them a single segment long.
# The same wires as crates/nec_solver/tests/support/unsplit_runs.rs, 20 m off: a straight
# run one segment long and too short to split (FND-504) between a junction and a bend, and
# between two bends. The section graph cannot take the first, so Hallén refuses it
# (FND-251), as the CLI does; of the second it solves the deck and models no bend.
STUB_TEE = """\
GW 91 3 20 0 5 20 0 5.0015 1e-7
GW 92 3 20 0 5 20 0.0015 5 1e-7
GW 93 1 20 0 5 20.0000025 0 5 1e-7
GW 94 3 20.0000025 0 5 20.0000025 0 4.9985 1e-7
"""
STUB_JOG = """\
GW 91 3 20 0 5 20 0 5.0015 1e-7
GW 92 1 20 0 5.0015 20.0000025 0 5.0015 1e-7
GW 93 3 20.0000025 0 5.0015 20.0000025 0 5.003 1e-7
"""


def beside_a_dipole(stub):
    return (
        f"GW 1 21 0 0 -5 0 0 5 0.001\n{stub}GE 0\nEX 0 1 11 0 1.0 0.0\n"
        "FR 0 1 0 0 14.2 0.0\nEN\n"
    )


TEE_JUNCTION = beside_a_dipole(STUB_TEE)


# A wire fed on its end segment (FND-294).
END_FED = """\
GW 1 11 0 0 0 0 0 5 0.001
GE 0
EX 0 1 1 0 1.0 0.0
FR 0 1 0 0 29.9 0.0
EN
"""

# A 10 m wire fed through a 50-ohm line on its end segment (FND-311).
END_FED_THROUGH_A_LINE = """\
GW 1 11 0 0 -5 0 0 5 0.001
GW 3 5 100 0 -0.25 100 0 0.25 0.001
GE 0
EX 0 3 3 0 1.0 0.0
TL 1 1 3 3 50 3.0 0 0 0 0
FR 0 1 0 0 14.2 0.0
EN
"""

# It solves, with no bend modelled, and the bent-conductor caveat names the MPIE (FND-251).
UNSPLIT_RUN = beside_a_dipole(STUB_JOG)

CROSSING_WIRES_BAD_FEED = CROSSING_WIRES.replace("EX 0 1 6 0", "EX 0 1 999 0")


ARC_HALF_CIRCLE = """\
CE
GA 1 10 0.5 0 180 .001
GE 0
EX 0 1 2 0 1 0
FR 0 1 0 0 30 0
EN
"""


def test_a_hallen_only_refusal_names_the_solver_argument():
    """FND-271: the refusal names the bindings' own way to the MPIE, not a CLI flag."""
    with pytest.raises(RuntimeError) as err:
        fnec_py.solve_deck_str(ARC_HALF_CIRCLE)
    text = str(err.value)
    assert text.count('pass solver="mpie"') == 1, text
    assert "--solver" not in text, text
    fnec_py.solve_deck_str(ARC_HALF_CIRCLE, solver="mpie")


def test_a_deck_with_two_faults_names_the_one_the_cli_names():
    """FND-180: the refusals run before the excitation is built, on every frontend.

    With crossing wires AND a feed on a segment that does not exist, the CLI and
    the worker name the geometry; these bindings used to name the missing
    segment, because they built the excitation first.
    """
    with pytest.raises(RuntimeError, match="intersecting-wire"):
        fnec_py.solve_deck_str(CROSSING_WIRES_BAD_FEED)


@pytest.mark.parametrize(
    "deck,fragment",
    [
        (CROSSING_WIRES, "intersecting-wire"),
        (BURIED_OVER_PEC, "lies in the ground plane"),
        (TEE_JUNCTION, "a junction where three or more wires meet"),
    ],
)
def test_geometry_the_cli_refuses_is_refused_here_too(deck, fragment):
    """Geometry outside the solver's supported class must raise, not return a number.

    These bindings used to go straight from build_geometry to solve_hallen, so a
    deck the CLI rejects outright produced a plausible-looking impedance here.
    """
    with pytest.raises(RuntimeError, match=fragment):
        fnec_py.solve_deck_str(deck)


def test_a_clean_deck_solves_with_no_warnings():
    """Negative control: the rejection above must not be rejecting everything."""
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        result = fnec_py.solve_deck_str(DIPOLE_14MHZ)
    assert result["z_re"] > 0.0
    assert caught == [], f"unexpected warnings: {[str(w.message) for w in caught]}"


@pytest.mark.parametrize(
    "deck,basis,fragment",
    [
        (LOW_OVER_GROUND, "pulse", "above finite ground"),
        # The remedy names the bindings' own argument now, not the CLI's flag:
        # `fnec_py` gained `solver="mpie"` in FND-055, so pointing a Python caller
        # at a different program stopped being the right advice.
        # The pulse basis solves such a run; the default refuses it (below).
        (UNSPLIT_RUN, "pulse", 'pass solver="mpie"'),
        # FND-294: a feed on a free-end segment.
        (END_FED, None, "at a free wire end"),
        # FND-311: a network port at a free end that the network drives.
        (END_FED_THROUGH_A_LINE, None, "carries the drive from feedpoint"),
        # FND-339: an EX 5 is solved as an EX 0, and says so.
        (
            "CE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\nEX 5 1 26 0 1.0 0.0\n"
            "FR 0 1 0 0 14.2 0\nEN\n",
            None,
            "EX 5 is solved as an EX 0",
        ),
    ],
)
def test_solvable_but_caveated_decks_emit_a_user_warning(deck, basis, fragment):
    """A deck that solves unreliably must say so, as a filterable UserWarning."""
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        fnec_py.solve_deck_str(deck, hallen_basis=basis)
    messages = [str(w.message) for w in caught]
    assert any(w.category is UserWarning for w in caught), f"not UserWarnings: {caught}"
    assert any(fragment in m for m in messages), f"missing {fragment!r} in {messages}"


#: An inverted V fed on a wire of one 20 mm segment.
SHORT_FEED_VEE = """\
CE
GW 2 21 -4.34 0 7.5 -0.01 0 10 .001
GW 1 1 -0.01 0 10 0.01 0 10 .001
GW 3 21 0.01 0 10 4.34 0 7.5 .001
GE 0
EX 0 1 1 0 1 0
FR 0 1 0 0 14.2 0
EN
"""


def test_a_split_run_is_warned_of_in_the_pulse_basis_only():
    """FND-504: a straight run one segment long is solved in three pieces, which the pulse
    basis can get tens of ohms wrong. The warning names the run and this module's own way
    to the linear basis, and is not raised in that basis or by the MPIE."""

    def said(**kw):
        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            fnec_py.solve_deck_str(SHORT_FEED_VEE, **kw)
        return [str(w.message) for w in caught if "three pieces" in str(w.message)]

    pulse = said(hallen_basis="pulse")
    assert len(pulse) == 1, pulse
    assert "tag 1 segment 1, 20 mm long" in pulse[0], pulse
    assert pulse[0].endswith('pass hallen_basis="linear"'), pulse
    assert (said(), said(hallen_basis="linear"), said(solver="mpie")) == ([], [], [])
    # The current table is the deck's 43 segments, the run's thirds not among them.
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        rows = fnec_py.solve_currents_deck_str(SHORT_FEED_VEE, hallen_basis="pulse")["currents"]
    names = [(r["tag"], r["seg"]) for r in rows]
    assert names == [(t, s) for t, n in ((2, 21), (1, 1), (3, 21)) for s in range(1, n + 1)]


def test_a_superseded_fr_card_is_named_once():
    """FND-390: the superseded-`FR` caveat moved into the one solver-neutral list,
    which `diagnose` returns; the bindings must still say it. A control: this
    frontend drops a repeated message (`emit_warnings`), so it cannot see a
    second copy; the library test in `validate.rs` pins that."""
    deck = DIPOLE_14MHZ.replace(
        "FR 0 1 0 0 14.0 0.0", "FR 0 1 0 0 28.0 0.0\nFR 0 1 0 0 14.0 0.0"
    )
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        fnec_py.solve_deck_str(deck)
    messages = [str(w.message) for w in caught]
    assert sum("is superseded by" in m for m in messages) == 1, messages


def test_sweep_does_not_repeat_the_same_caveat_per_frequency():
    """A geometry caveat is about the geometry, not about one frequency point."""
    deck = LOW_OVER_GROUND.replace(
        "FR 0 1 0 0 14.2 0.0", "FR 0 5 0 0 14.2 0.0"
    )
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        records = fnec_py.sweep_deck_str(deck)
    assert len(records) == 5
    messages = [str(w.message) for w in caught]
    assert len(messages) == len(set(messages)), f"duplicate warnings: {messages}"
    assert len(messages) < len(records), f"one warning per point, not deduped: {messages}"


def test_a_warning_can_be_escalated_to_an_error():
    """The caveats are real Python warnings, so `-W error` style filtering works."""
    with warnings.catch_warnings():
        warnings.simplefilter("error")
        with pytest.raises(UserWarning, match="above finite ground"):
            fnec_py.solve_deck_str(LOW_OVER_GROUND, hallen_basis="pulse")


# --- cross-frontend parity for NT decks (FND-015) ---------------------------

def test_nt_deck_matches_the_corpus_reference():
    """An `NT` card must change the answer here exactly as it does in the CLI.

    `build_nt_stamps` used to be called only from the CLI, so this deck solved to
    the *plain-dipole* 74.243 + j13.900 here while the CLI gave 70.633 + j14.009 —
    the same deck, two frontends, 3.6 ohm apart. The reference value below is the
    CLI-produced corpus entry, so this assertion is red against the old behaviour.
    """
    import json

    root = os.path.join(os.path.dirname(__file__), "..", "..", "..")
    deck_path = os.path.join(root, "corpus", "dipole-nt-tl-equiv-freesp-51seg.nec")
    with open(deck_path) as f:
        deck = f.read()
    with open(os.path.join(root, "corpus", "reference-results.json")) as f:
        want = json.load(f)["cases"]["dipole-nt-tl-equiv-freesp-51seg"][
            "feedpoint_impedance"
        ]

    got = fnec_py.solve_deck_str(deck)
    assert abs(got["z_re"] - want["real_ohm"]) < 0.05, (
        f"NT stamp missing or wrong: got {got['z_re']}, reference {want['real_ohm']}"
    )
    assert abs(got["z_im"] - want["imag_ohm"]) < 0.05, (
        f"NT stamp missing or wrong: got {got['z_im']}, reference {want['imag_ohm']}"
    )


def test_a_deck_without_nt_is_unaffected():
    """Negative control: the seam must not perturb a deck that has no NT card.

    Read from the corpus rather than hardcoded, so this tracks the same source of
    truth as its sibling above instead of drifting from it.
    """
    import json

    root = os.path.join(os.path.dirname(__file__), "..", "..", "..")
    with open(os.path.join(root, "corpus", "dipole-freesp-51seg.nec")) as f:
        plain = fnec_py.solve_deck_str(f.read())
    with open(os.path.join(root, "corpus", "reference-results.json")) as f:
        want = json.load(f)["cases"]["dipole-freesp-51seg"]["feedpoint_impedance"]
    assert abs(plain["z_re"] - want["real_ohm"]) < 0.05, (
        f"plain dipole moved: got {plain['z_re']}, reference {want['real_ohm']}"
    )


def test_a_negative_resistance_deck_raises_a_warning():
    """A physically impossible result must not be returned silently (FND-014).

    `warn_if_negative_resistance` was private to the CLI with a single call site,
    so this deck solved to a negative feedpoint resistance here with no caveat at
    all — the same number the CLI has flagged since PH9-CHK-005.
    """
    import warnings as pywarnings

    root = os.path.join(os.path.dirname(__file__), "..", "..", "..")
    # An L cut far too coarsely, wrong on purpose: its header says why.
    fixture = "apps/nec-cli/tests/fixtures/fnd504/coarse-l-negative-r.nec"
    with open(os.path.join(root, fixture)) as f:
        deck = f.read()

    with pywarnings.catch_warnings(record=True) as caught:
        pywarnings.simplefilter("always")
        got = fnec_py.solve_deck_str(deck, hallen_basis="pulse")

    assert got["z_re"] < 0.0, f"fixture must produce Re Z < 0, got {got['z_re']}"
    texts = [str(w.message) for w in caught]
    assert any("negative resistance" in t for t in texts), (
        f"impossible result returned without a caveat: {texts}"
    )


PHASED_PAIR = """CE
GW 1 21 0 0 -2.5 0 0 2.5 0.001
GW 2 21 1.25 0 -2.5 1.25 0 2.5 0.001
GE 0
EX 0 2 11 0 -0.7071 -0.7071
EX 0 1 11 0 1 0
FR 0 1 0 0 29.9 0
EN
"""


def test_a_phased_arrays_absorbing_port_raises_no_negative_resistance_warning():
    """FND-330: nec2c 1.3.1 prints feed 2 of this pair at -6.3977 + j53.763 Ω and
    its net input power is +5.0318e-3 W: a passive array, whose absorbing port is
    no defect. Decided on net power, not on the row's sign."""
    import warnings as pywarnings

    with pywarnings.catch_warnings(record=True) as caught:
        pywarnings.simplefilter("always")
        got = fnec_py.solve_deck_str(PHASED_PAIR)
        swept = fnec_py.sweep_deck_str(PHASED_PAIR.replace("FR 0 1 0 0 29.9 0", "FR 0 5 0 0 29.5 0.2"))

    assert got["z_re"] < 0.0, "the first feed is the absorbing port"
    assert len(swept) == 5
    texts = [str(w.message) for w in caught]
    assert not any("negative" in t for t in texts), texts


def test_a_clean_deck_raises_no_negative_resistance_warning():
    """Negative control: the tripwire must not fire on a sound deck."""
    import warnings as pywarnings

    root = os.path.join(os.path.dirname(__file__), "..", "..", "..")
    with open(os.path.join(root, "corpus", "dipole-freesp-51seg.nec")) as f:
        deck = f.read()

    with pywarnings.catch_warnings(record=True) as caught:
        pywarnings.simplefilter("always")
        got = fnec_py.solve_deck_str(deck)

    assert got["z_re"] > 0.0
    texts = [str(w.message) for w in caught]
    assert not any("negative resistance" in t for t in texts), texts


def test_a_plane_wave_is_not_read_as_the_feedpoint():
    """FND-031, still pinned — but the deck is now refused (FND-050).

    A plane wave has no feedpoint: its tag/segment fields carry NTHETA and NPHI,
    so this deck used to report segment 3, a grid dimension, as the antenna
    feedpoint where the CLI reported segment 26.

    The deck is refused now, because a plane wave beside a driven source is a mix
    fnec will not solve and NEC-2 does not superpose either — nec2c answers it
    identically to the same deck with the plane wave deleted. So the assertion
    moved from the resolved feedpoint to the refusal's text; it is the same fact,
    and it still fails if the plane wave is read as the feedpoint.
    """
    root = os.path.join(os.path.dirname(__file__), "..", "..", "..")
    path = os.path.join(root, "corpus", "dipole-planewave-then-source-51seg.nec")
    with open(path) as f:
        deck = f.read()

    with pytest.raises(Exception) as excinfo:
        fnec_py.solve_deck_str(deck)
    message = str(excinfo.value)
    assert "tag 1 segment 26" in message, (
        f"the refusal must name the voltage source, not the plane wave: {message}"
    )
    assert "plane wave" in message, message


def test_a_current_source_deck_solves_and_agrees_with_the_cli():
    """FND-045: this used to raise "use the fnec CLI for this deck".

    The machinery was in `nec_solver` all along — `solve_hallen_current_source` —
    and the bindings simply never called it. The assertion is the CLI's
    corpus-pinned value, so the two frontends cannot drift apart.
    """
    root = os.path.join(os.path.dirname(__file__), "..", "..", "..")
    with open(os.path.join(root, "corpus", "dipole-ex4-freesp-51seg.nec")) as f:
        got = fnec_py.solve_deck_str(f.read())

    # Read from the file the CLI's corpus gate reads, so a re-pin moves this
    # check with it (its copy here had drifted from the corpus before FND-227).
    with open(os.path.join(root, "corpus", "reference-results.json")) as f:
        want = json.load(f)["cases"]["dipole-ex4-freesp-51seg"]["feedpoint_impedance"]
    assert abs(got["z_re"] - want["real_ohm"]) < 0.05, got["z_re"]
    assert abs(got["z_im"] - want["imag_ohm"]) < 0.05, got["z_im"]
    # And it names the current source, not some other EX card.
    assert (got["tag"], got["seg"]) == (1, 26), got


def test_a_deck_with_two_kinds_of_source_is_refused():
    """FND-036: refused rather than answered with a hundredfold error."""
    root = os.path.join(os.path.dirname(__file__), "..", "..", "..")
    with open(os.path.join(root, "corpus", "dipole-mixed-sources-51seg.nec")) as f:
        deck = f.read()

    try:
        fnec_py.solve_deck_str(deck)
    except Exception as e:  # noqa: BLE001 — the message is the assertion
        assert "both a voltage source" in str(e), str(e)
    else:
        raise AssertionError("a mixed-source deck must not solve")



def test_the_bindings_offer_the_mpie_solver():
    """FND-055: `fnec_py` was the last frontend without a solver choice.

    The CLI has `--solver mpie` and the GUI a picker, so a Python caller with a
    degree-3 junction was told to reach for a different program. The assertion is
    the CLI's pinned value, so the frontends cannot drift.
    """
    y_junction = (
        "CM Y-junction, feed mid arm 1\nCE\n"
        "GW 1 20 0.0 0.0 0.0 5.0 0.0 0.0 0.001\n"
        "GW 2 20 0.0 0.0 0.0 -2.5 4.330127 0.0 0.001\n"
        "GW 3 20 0.0 0.0 0.0 -2.5 -4.330127 0.0 0.001\n"
        "GE 0\nFR 0 1 0 0 14.2 0\nEX 0 1 10 0 1.0 0.0\nEN\n"
    )
    got = fnec_py.solve_deck_str(y_junction, solver="mpie")
    # FND-157: was 63.673674 - j322.199211; nec2c 67.215 - j63.033.
    # FND-224: 65.437925 - j61.604612 with the one-node feed, FND-527: 67.442 - j63.676 before.
    assert abs(got["z_re"] - 66.978320) < 0.05, got
    assert abs(got["z_im"] - -62.550897) < 0.05, got


def test_the_default_solver_is_unchanged():
    """Existing callers pass no solver and must get exactly what they got before."""
    deck = (
        "CM dipole\nCE\nGW 1 51 0 0 -5.282 0 0 5.282 0.001\nGE 0\n"
        "EX 0 1 26 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n"
    )
    default = fnec_py.solve_deck_str(deck)
    explicit = fnec_py.solve_deck_str(deck, solver="hallen")
    assert default == explicit


def test_an_unknown_solver_name_is_refused():
    with pytest.raises(ValueError) as excinfo:
        fnec_py.solve_deck_str("GW 1 21 0 0 -1 0 0 1 0.001\nGE 0\nEN\n", solver="wishful")
    assert "wishful" in str(excinfo.value)


def test_a_sweep_reports_negative_resistance_once_not_per_point():
    """FND-032: the per-point sentence embeds `Re Z = {z_re:.3}`, so every point's
    text differs and dedup on message identity fails. A junctioned sweep raised one
    UserWarning per frequency; the GUI had aggregated and the bindings had not.
    """
    # An L cut far too coarsely (apps/nec-cli/tests/fixtures/fnd504, wrong on purpose),
    # negative at every point from 14 to 16 MHz (Re Z -388 to -175 ohm). It was a U whose
    # middle run is one segment long until the solve split that (FND-504). The test once
    # passed with NO negative point at all, because it allowed "<= 1" and checked the text
    # only "if" there was one. It now requires exactly one.
    junction = (
        "CM L cut far too coarsely\nCE\n"
        "GW 1 4 44.4 0 0 0 0 0 .01\n"
        "GW 2 6 0 0 0 0 0 21.9 .01\n"
        "GE 0\nEX 0 1 2 0 1 0\nFR 0 11 0 0 14 0.2\nEN\n"
    )
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        fnec_py.sweep_deck_str(junction, hallen_basis="pulse")
    # Both sentences: the per-point one says "negative resistance", the sweep
    # aggregate "negative feedpoint resistance". Filtering on the first alone
    # counted zero aggregates, which "<= 1" then accepted — the test could not
    # fail on any fixture.
    negative = [w for w in caught if "negative" in str(w.message) and "resistance" in str(w.message)]
    assert len(negative) == 1, (
        f"expected one aggregate line, got {len(negative)}: "
        f"{[str(w.message)[:60] for w in negative]}"
    )
    assert "11 of 11 sweep points report negative" in str(negative[0].message)


NO_EX = """CM nothing drives this
CE
GW 1 21 0 0 -5.282 0 0 5.282 0.001
GE 0
FR 0 1 0 0 14.2 0.0
EN
"""


def test_an_undriven_deck_is_refused():
    """A deck with no EX card has no solve, and must not answer with one.

    These bindings had no no-EX check of their own; they reached a refusal only
    by failing to find a feedpoint after the solve had already run. The check is
    in `pre_solve_error` now, which is the gate all four frontends call, so this
    fails before any matrix is filled.
    """
    with pytest.raises(RuntimeError, match="no EX card"):
        fnec_py.solve_deck_str(NO_EX)


def test_the_sweep_entry_point_refuses_it_too():
    """Two entry points, one predicate.

    Both funnel through `solve_at_freq`, so this is a wiring check rather than
    two independent validations — an earlier version of this docstring claimed
    the latter, which the module's own comment on `solve_at_freq` contradicts.
    It still earns its place: `sweep_deck_str` returns an empty list without
    solving when the deck has no `FR`, so the order of its early exits is a real
    thing to pin.
    """
    with pytest.raises(RuntimeError, match="no EX card"):
        fnec_py.sweep_deck_str(NO_EX)


NO_FR = """CM no FR card
CE
GW 1 21 0 0 -5.282 0 0 5.282 0.001
GE 0
EX 0 1 11 0 1.0 0.0
EN
"""


def test_both_entry_points_refuse_a_deck_with_no_frequency():
    """`sweep_deck_str` returned `[]` here while `solve_deck_str` raised.

    Two functions in one module disagreeing about the same deck, and the sweep
    half returning the empty-list-standing-for-an-error shape that
    `docs/json-output-schema.md` now tells consumers not to read that way
    (FND-070). Both raise now, with the sentence all four frontends share.

    Parametrised over both entry points rather than written twice: the defect
    was precisely that one of them was fixed and the other was not.
    """
    for name, fn in [
        ("solve_deck_str", fnec_py.solve_deck_str),
        ("sweep_deck_str", fnec_py.sweep_deck_str),
    ]:
        with pytest.raises(RuntimeError, match="no frequency to solve at") as exc:
            fn(NO_FR)
        # The bindings have no --sweep-config, so they must not advertise one.
        assert "--sweep-config" not in str(exc.value), name


def test_a_deck_with_an_fr_card_still_sweeps():
    """The control: the refusal must key on the missing frequency, nothing else."""
    deck = NO_FR.replace("EN\n", "FR 0 2 0 0 14.0 0.1\nEN\n")
    rows = fnec_py.sweep_deck_str(deck)
    assert len(rows) == 2, rows


def test_a_monopole_on_pec_ground_solves():
    """FND-082: a wire standing on perfect ground is solved by images, as on the CLI."""
    got = fnec_py.solve_deck_str(
        "GW 1 26 0 0 0 0 0 5.282 0.001\nGE 1\nGN 1\nEX 0 1 1 0 1.0 0.0\nFR 0 1 0 0 14.2 0\nEN\n"
    )
    root = os.path.join(os.path.dirname(__file__), "..", "..", "..")
    with open(os.path.join(root, "corpus", "reference-results.json")) as f:
        want = json.load(f)["cases"]["monopole-pec-26seg"]["feedpoint_impedance"]
    assert abs(got["z_re"] - want["real_ohm"]) < 0.05, got["z_re"]


# A λ/2 dipole receiving a linear plane wave from θ=30°, φ=0 (EX 1). It has an EX
# card and a perfectly good solve; what it has not got is a feedpoint.
RECEIVE = """CE
GW 1 51 0 0 -5.282 0 0 5.282 0.001
GE
EX 1 1 1 0 30 0 0
FR 0 1 0 0 14.2 0
EN
"""

# nec2c 1.3.1 "CURRENTS AND LOCATION" for RECEIVE, captured 2026-07-02 (the same
# capture `crates/nec_solver/tests/planewave_nec2c.rs` gates in full).
RECEIVE_NEC2C = {
    1: complex(-1.1717e-3, 6.9702e-4),
    13: complex(-1.9993e-2, 1.2110e-2),
    26: complex(-2.6778e-2, 1.6886e-2),
    39: complex(-1.8034e-2, 1.2101e-2),
    51: complex(-9.5593e-4, 6.9600e-4),
}


def test_a_receive_deck_solves_for_its_currents():
    """FND-108: the bindings had no answer at all for a receive deck.

    Gated against nec2c, not against fnec's own CLI. The band is the absolute
    one the Rust test holds, 6% of the peak (fnec's own residual is 4%), so what
    this catches is a gross wiring error: a dropped sign or a zero vector
    anywhere, a row order shifted away from the centre, or an end-for-end
    reversal — measured to fail at segment 39, where the θ=30° drive makes the
    two halves differ by more than the band. It cannot tell wire currents from
    source currents: this deck has no network, so they are equal.
    """
    got = fnec_py.solve_currents_deck_str(RECEIVE)
    assert got["freq_mhz"] == pytest.approx(14.2)
    rows = got["currents"]
    assert [(r["tag"], r["seg"]) for r in rows] == [(1, k) for k in range(1, 52)]
    peak = abs(RECEIVE_NEC2C[26])
    for seg, want in RECEIVE_NEC2C.items():
        r = rows[seg - 1]
        i = complex(r["re"], r["im"])
        assert abs(i - want) < 0.06 * peak, (seg, i, want)
        assert r["mag"] == pytest.approx(abs(i))


def test_the_impedance_entry_points_name_the_currents_route():
    """A receive deck has no input impedance; the refusal says where to go.

    It used to read "no driven feedpoint (EX voltage source) found in deck",
    which is true and names no remedy (FND-108, FND-146).
    """
    for fn in (fnec_py.solve_deck_str, fnec_py.sweep_deck_str):
        with pytest.raises(RuntimeError, match="solve_currents_deck_str"):
            fn(RECEIVE)


def test_a_driven_deck_gives_the_same_currents_both_ways():
    """The currents entry point answers driven decks with the same solve: the
    feed current it lists prices to the impedance `solve_deck_str` reports."""
    z = fnec_py.solve_deck_str(DIPOLE_14MHZ)
    feed = fnec_py.solve_currents_deck_str(DIPOLE_14MHZ)["currents"][25]
    assert (feed["tag"], feed["seg"]) == (1, 26)
    zi = 1.0 / complex(feed["re"], feed["im"])
    assert zi.real == pytest.approx(z["z_re"], rel=1e-9)
    assert zi.imag == pytest.approx(z["z_im"], rel=1e-9)


TWO_SOURCES = """\
CE
GW 1 21 0 0 -2.5 0 0 2.5 0.001
GW 2 21 2.5 0 -2.5 2.5 0 2.5 0.001
GE 0
EX 0 1 11 0 1 0
EX 0 2 11 0 0 1
FR 0 1 0 0 29.9 0
EN
"""


def test_every_feedpoint_of_a_two_source_deck_is_returned():
    """FND-308: the dict carried the first feedpoint alone, with no marker.

    Two dipoles driven 1 V and j1 V, so the rows differ. nec2c 1.3.1 gives
    88.233 + j215.87 and 61.853 + j37.897 on 27 times the segments, and fnec is within
    1 % of them on these 21.
    """
    for rec in (fnec_py.solve_deck_str(TWO_SOURCES), fnec_py.sweep_deck_str(TWO_SOURCES)[0]):
        feeds = rec["feedpoints"]
        assert len(feeds) == 2, rec
        # The top level is the first element, key for key.
        for key in ("tag", "seg", "z_re", "z_im", "z_abs", "z_arg_deg"):
            assert feeds[0][key] == rec[key], (key, rec)
        for fp, (tag, want) in zip(feeds, [(1, complex(88.233, 215.87)), (2, complex(61.853, 37.897))]):
            assert (fp["tag"], fp["seg"]) == (tag, 11), fp
            got = complex(fp["z_re"], fp["z_im"])
            assert abs(got - want) / abs(want) < 0.01, (tag, got, want)


def test_a_one_source_deck_has_a_one_element_feedpoints_list():
    """The control: one source, one element, equal to the top level."""
    rec = fnec_py.solve_deck_str(DIPOLE_14MHZ)
    assert len(rec["feedpoints"]) == 1, rec
    assert rec["feedpoints"][0]["z_re"] == rec["z_re"], rec


def test_two_ex_cards_on_one_segment_are_one_feedpoint_with_a_warning():
    """FND-305: NEC-2 drives a segment with the last type-0 card naming it.

    Two cards (1 V, then 0.5 V) are one feedpoint, priced at the drive applied, so
    the impedance is the 0.5 V deck's; the overridden card earns a UserWarning.
    """
    deck = (
        "CE\nGW 1 21 0 0 -5.282 0 0 5.282 0.001\nGE 0\n"
        "EX 0 1 11 0 1 0\nEX 0 1 11 0 0.5 0\nFR 0 1 0 0 14.2 0\nEN\n"
    )
    half = deck.replace("EX 0 1 11 0 1 0\n", "")
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        rec = fnec_py.solve_deck_str(deck)
    assert len(rec["feedpoints"]) == 1, rec
    assert abs(rec["z_re"] - fnec_py.solve_deck_str(half)["z_re"]) < 1e-9, rec
    messages = [str(w.message) for w in caught]
    assert any("NEC-2 applies only the last" in m for m in messages), messages


def test_the_residual_caveat_fires_when_the_threshold_is_crossed(monkeypatch):
    """FND-302 positive control through the bindings' real solve.

    No corpus deck reaches the 1e-5 default, so the threshold comes from
    FNEC_HALLEN_REL_RESIDUAL_CAVEAT, which every frontend reads. At 1e-30 the
    dipole's residual is above it and the caveat is raised once; unset, it is not.
    """
    monkeypatch.setenv("FNEC_HALLEN_REL_RESIDUAL_CAVEAT", "1e-30")
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        fnec_py.solve_deck_str(DIPOLE_14MHZ)
    fired = [str(w.message) for w in caught if "FND-302" in str(w.message)]
    assert len(fired) == 1, [str(w.message) for w in caught]
    monkeypatch.delenv("FNEC_HALLEN_REL_RESIDUAL_CAVEAT")
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        fnec_py.solve_deck_str(DIPOLE_14MHZ)
    assert not [w for w in caught if "FND-302" in str(w.message)]


TWO_PARALLEL_WIRES = """\
CM Two parallel wires, the first fed
CE
GW 1 51 0.0 0.0 -5.0 0.0 0.0 5.0 0.001
GW 2 51 2.0 0.0 -5.0 2.0 0.0 5.0 0.001
GE 0
EX 0 1 26 0 1.0 0.0
FR 0 1 0 0 14.0 0.0
EN
"""


#: A run one segment long, too short to split. (No T here: a T-shaped antenna in
#: the linear basis is the Hallen gate's to solve first.)
ONE_SEGMENT_PIECE = UNSPLIT_RUN


def test_the_linear_hallen_basis_solves_separate_wires_and_refuses_others_by_route():
    """FND-504 (PR 6): ``hallen_basis="linear"`` reaches the Hallén session, which
    solves separate conductors in free space (PR 9c; these are straight) and says so, with a
    number that is not the pulse basis's, their loads included (PR 7); a one-segment
    piece between two bends that is too short to split is refused naming its route."""
    lin = fnec_py.solve_deck_str(DIPOLE_14MHZ, hallen_basis="linear")
    pulse = fnec_py.solve_deck_str(DIPOLE_14MHZ, hallen_basis="pulse")
    assert lin["hallen_basis"] == "linear"
    gap = abs(complex(lin["z_re"], lin["z_im"]) - complex(pulse["z_re"], pulse["z_im"]))
    assert gap > 0.1, f"linear {lin} against pulse {pulse}"
    # A series load at the feed shifts Z by itself.
    ex = next(line for line in DIPOLE_14MHZ.splitlines() if line.startswith("EX "))
    _, _, tag, seg, *_ = ex.split()
    loaded = fnec_py.solve_deck_str(
        DIPOLE_14MHZ.replace(ex, f"LD 4 {tag} {seg} {seg} 50 20\n{ex}"),
        hallen_basis="linear",
    )
    shift = complex(loaded["z_re"], loaded["z_im"]) - complex(lin["z_re"], lin["z_im"])
    assert abs(shift - (50 + 20j)) < 1e-4, f"loaded {loaded} against {lin}"
    assert all(
        p["hallen_basis"] == "linear"
        for p in fnec_py.sweep_deck_str(SWEEP_3FREQ, hallen_basis="linear")
    )
    currents = fnec_py.solve_currents_deck_str(DIPOLE_14MHZ, hallen_basis="linear")
    assert currents["hallen_basis"] == "linear"
    pair = fnec_py.solve_deck_str(TWO_PARALLEL_WIRES, hallen_basis="linear")
    assert pair["hallen_basis"] == "linear"
    alone = fnec_py.solve_deck_str(
        "\n".join(line for line in TWO_PARALLEL_WIRES.splitlines() if not line.startswith("GW 2")),
        hallen_basis="linear",
    )
    assert abs(pair["z_re"] - alone["z_re"]) > 10, f"{pair} against {alone}"
    currents = fnec_py.solve_currents_deck_str(TWO_PARALLEL_WIRES, hallen_basis="linear")
    assert currents["hallen_basis"] == "linear"
    with pytest.raises(RuntimeError, match=r"\(one-segment-section\)"):
        fnec_py.solve_deck_str(ONE_SEGMENT_PIECE, hallen_basis="linear")
    with pytest.raises(RuntimeError, match=r"\(one-segment-section\)"):
        fnec_py.solve_currents_deck_str(ONE_SEGMENT_PIECE, hallen_basis="linear")


def test_the_linear_hallen_basis_solves_a_receive_deck():
    """FND-504 (PR 9e): a plane-wave deck under ``hallen_basis="linear"`` answers in that
    basis, near nec2c's currents and nearer than the pulse basis at the peak. The wave is
    60 degrees off broadside, so the wire is not the Hallen gate's receiving antenna."""
    lin = fnec_py.solve_currents_deck_str(RECEIVE, hallen_basis="linear")
    pulse = fnec_py.solve_currents_deck_str(RECEIVE, hallen_basis="pulse")
    assert (lin["hallen_basis"], pulse["hallen_basis"]) == ("linear", "pulse")
    i = {
        name: {c["seg"]: complex(c["re"], c["im"]) for c in r["currents"]}
        for name, r in (("linear", lin), ("pulse", pulse))
    }
    want = RECEIVE_NEC2C[26]
    off = {name: abs(v[26] - want) / abs(want) for name, v in i.items()}
    assert off["linear"] < off["pulse"] < 0.05, off


#: A 5 m square of 1 mm wire at 10 Hz, a loop far smaller than a wavelength.
SMALL_LOOP = """\
CE
GW 1 7 0 0 0 5 0 0 0.001
GW 2 7 5 0 0 5 0 5 0.001
GW 3 7 5 0 5 0 0 5 0.001
GW 4 7 0 0 5 0 0 0 0.001
GE 0
EX 0 1 4 0 1 0
FR 0 1 0 0 0.00001 0
EN
"""


def test_a_nearly_singular_linear_solve_warns():
    """PR 9h: a system that is nearly singular is announced, where the numbers look
    plausible, and the same loop at 14 MHz is not."""

    def said(deck):
        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            fnec_py.solve_deck_str(deck, hallen_basis="linear")
        return sum("nearly singular" in str(w.message) for w in caught)

    assert (said(SMALL_LOOP), said(SMALL_LOOP.replace("0.00001", "14"))) == (1, 0)


#: A square of four wires, 3 m up.
RING = """\
CE
GW 1 6 0 0 3 2.5 0 3 0.001
GW 2 6 2.5 0 3 2.5 0 5.5 0.001
GW 3 6 2.5 0 5.5 0 0 5.5 0.001
GW 4 6 0 0 5.5 0 0 3 0.001
GE 0
GN 0 0 0 0 13 0.005
EX 0 1 3 0 1 0
FR 0 1 0 0 14 0
EN
"""

#: Two legs on a perfect ground and a bar across them: a loop only with its image.
ARCH = """\
CE
GW 1 6 0 0 0 0 0 2.5 0.001
GW 2 6 0 0 2.5 3 0 2.5 0.001
GW 3 6 3 0 2.5 3 0 0 0.001
GE 1
GN 1
EX 0 2 3 0 1 0
FR 0 1 0 0 14 0
EN
"""


def test_the_linear_caveats_reach_grounded_and_receiving_decks():
    """PR 9i: the missing reference and the near-singular system are said over the ground,
    on it and under a plane wave, by both entry points; the first in the linear basis
    alone."""

    def said(solve, deck, text, basis):
        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            result = solve(deck, hallen_basis=basis)
        assert result["hallen_basis"] == basis
        return sum(text in str(w.message) for w in caught)

    def wave(deck):
        ex = next(line for line in deck.splitlines() if line.startswith("EX "))
        return deck.replace(ex, "EX 1 1 1 0 60 20 0")

    z, currents = fnec_py.solve_deck_str, fnec_py.solve_currents_deck_str
    closed, through = "this closed loop", "this loop closed through the ground"
    for solve, deck, text in [
        (z, RING, closed),
        (currents, wave(RING), closed),
        (z, ARCH, through),
        (currents, wave(ARCH), through),
    ]:
        for basis, want in [("linear", 1), ("pulse", 0)]:
            assert said(solve, deck, text, basis) == want, (text, basis)
    assert said(currents, wave(SMALL_LOOP), "nearly singular", "linear") == 1


def test_an_explicit_linear_basis_is_the_default_exactly():
    """FND-504 (PR 11): with no ``hallen_basis`` the answer is the linear basis's exactly,
    and says so; ``hallen_basis="pulse"`` answers another number and names itself; the
    MPIE's result names no basis."""
    default = fnec_py.solve_deck_str(DIPOLE_14MHZ)
    assert default == fnec_py.solve_deck_str(DIPOLE_14MHZ, hallen_basis="linear")
    assert default["hallen_basis"] == "linear"
    assert fnec_py.sweep_deck_str(SWEEP_3FREQ) == fnec_py.sweep_deck_str(
        SWEEP_3FREQ, hallen_basis="linear"
    )
    currents = fnec_py.solve_currents_deck_str(DIPOLE_14MHZ)
    assert currents == fnec_py.solve_currents_deck_str(DIPOLE_14MHZ, hallen_basis="linear")
    assert currents["hallen_basis"] == "linear"
    pulse = fnec_py.solve_deck_str(DIPOLE_14MHZ, hallen_basis="pulse")
    assert pulse["hallen_basis"] == "pulse"
    assert pulse["z_re"] != default["z_re"]
    sweep = fnec_py.sweep_deck_str(SWEEP_3FREQ, hallen_basis="pulse")
    assert all(p["hallen_basis"] == "pulse" for p in sweep)
    currents = fnec_py.solve_currents_deck_str(DIPOLE_14MHZ, hallen_basis="pulse")
    assert currents["hallen_basis"] == "pulse"
    assert "hallen_basis" not in fnec_py.solve_deck_str(DIPOLE_14MHZ, solver="mpie")
    # No fallback: a run the linear basis has no rows for is refused, naming the way out.
    with pytest.raises(RuntimeError, match='hallen_basis="pulse"'):
        fnec_py.solve_deck_str(UNSPLIT_RUN)


def test_the_hallen_basis_keyword_is_refused_where_it_does_not_apply():
    """FND-504: the keyword belongs to ``solver="hallen"``, and takes ``pulse`` or
    ``linear`` only."""
    with pytest.raises(ValueError, match="applies to solver='hallen' only"):
        fnec_py.solve_deck_str(DIPOLE_14MHZ, solver="mpie", hallen_basis="pulse")
    with pytest.raises(ValueError, match=r"unknown hallen_basis 'sinusoidal' \(expected: pulse\|linear\)"):
        fnec_py.solve_deck_str(DIPOLE_14MHZ, hallen_basis="sinusoidal")


#: A 5 m wire 0.5 m over average soil at 29.9 MHz, `{n}` segments, fed in the middle.
LOW_WIRE = """\
CE
GW 1 {n} -2.5 0 {h} 2.5 0 {h} 0.001
GE 0
GN 2 0 0 0 13 0.005
EX 0 1 {feed} 0 1 0
FR 0 1 0 0 29.9 0
EN
"""


def test_the_ground_solver_argument_puts_the_surface_wave_into_the_solve():
    """A real ground is solved with its surface wave, and the answer says so, near nec2c's
    70.9 + j47.1 (FND-526); ``ground_solver="rcm"`` is the simpler ground, and its warning
    names the argument."""

    def solve(deck, **kwargs):
        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            got = fnec_py.solve_deck_str(deck, **kwargs)
        return got, " ".join(str(w.message) for w in caught)

    deck = LOW_WIRE.format(n=21, feed=11, h=0.5)
    rcm, said = solve(deck, ground_solver="rcm")
    assert 'pass ground_solver="sommerfeld"' in said, said
    assert rcm["ground_solver"] == "rcm"
    wave, said = solve(deck)
    assert (wave["ground_solver"], said) == ("sommerfeld-applied", "")
    assert wave == solve(deck, ground_solver="sommerfeld")[0]
    assert abs(complex(wave["z_re"], wave["z_im"]) - (70.9 + 47.1j)) < 0.5, wave
    assert abs(wave["z_re"] - rcm["z_re"]) > 5, (wave, rcm)
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        swept = fnec_py.sweep_deck_str(deck)
        currents = fnec_py.solve_currents_deck_str(deck)
    assert [p["z_re"] for p in swept] == [wave["z_re"]]
    assert currents["ground_solver"] == "sommerfeld-applied"

    coarse, said = solve(LOW_WIRE.format(n=5, feed=3, h=0.1))
    assert coarse["ground_solver"] == "sommerfeld-declined-resolution"
    assert "each wire of tag 1: " in said and 'pass solver="mpie"' in said, said
    assert "only approximate" not in said, said
    assert "ground_solver=" not in said, said

    pulse, said = solve(deck, hallen_basis="pulse")
    assert pulse["ground_solver"] == "rcm"
    assert "above" in said and "ground_solver=" not in said, said

    assert "ground_solver" not in fnec_py.solve_deck_str(DIPOLE_14MHZ, ground_solver="sommerfeld")
    for kwargs, match in (
        ({"ground_solver": "norton"}, r"unknown ground_solver 'norton' \(expected: rcm\|sommerfeld\)"),
        ({"ground_solver": "rcm", "solver": "mpie"}, "applies to solver='hallen' only"),
        ({"ground_solver": "sommerfeld", "hallen_basis": "pulse"}, "needs hallen_basis='linear'"),
    ):
        with pytest.raises(ValueError, match=match):
            fnec_py.solve_deck_str(deck, **kwargs)


def test_a_sweep_says_once_what_it_says_of_the_deck():
    """The caveats that quote a frequency are said once for a sweep, at its worst point, and
    not once a point."""

    def said(deck, **kwargs):
        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            fnec_py.sweep_deck_str(deck, **kwargs)
        return [str(w.message) for w in caught]

    deck = LOW_WIRE.format(n=41, feed=21, h=0.5).replace("FR 0 1 0 0 29.9 0", "FR 0 4 0 0 20 5")
    low = said(deck, ground_solver="rcm")
    assert len(low) == 1 and "at 20.000000 MHz" in low[0], low
    sea = said(deck.replace("13 0.005", "81 5"))
    assert len(sea) == 1 and "conducts well" in sea[0], sea
