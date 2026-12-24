//! Small wires that keep a straight run one segment long, for tests of what such a run is
//! refused or cautioned for. Put them beside an antenna.
#![allow(dead_code)]

/// Three small wires 20 m off the antenna, joined by a straight run of one segment
/// 2.5 µm long between two bends. The solve splits every other such run (FND-504); a
/// third of this one would be under the junction tolerance (1 µm), so it stays whole and
/// the deck is what a deck with a one-segment run used to be: pulse models none of the
/// path's bends and says so, linear refuses it (`one-segment-section`). It does not
/// change the antenna's printed impedance. Tags 91 to 93.
pub const STUB_JOG: &str = "GW 91 3 20 0 5 20 0 5.0015 1e-7\n\
     GW 92 1 20 0 5.0015 20.0000025 0 5.0015 1e-7\n\
     GW 93 3 20.0000025 0 5.0015 20.0000025 0 5.003 1e-7\n";

/// [`STUB_JOG`] with a radius step at its run, 0.1 to 0.2 µm.
pub const STUB_STEP: &str = "GW 91 3 20 0 5 20 0 5.0015 1e-7\n\
     GW 92 1 20 0 5.0015 20.0000025 0 5.0015 1e-7\n\
     GW 93 3 20.0000025 0 5.0015 20.0000025 0 5.003 2e-7\n";

/// A T with such a run (tag 93) between its junction and a bend: refused by the Hallén
/// geometry (FND-251), solved by the MPIE. Tags 91 to 94.
pub const STUB_TEE: &str = "GW 91 3 20 0 5 20 0 5.0015 1e-7\n\
     GW 92 3 20 0 5 20 0.0015 5 1e-7\n\
     GW 93 1 20 0 5 20.0000025 0 5 1e-7\n\
     GW 94 3 20.0000025 0 5 20.0000025 0 4.9985 1e-7\n";

/// A closed loop with such a run (tag 94): refused and solved as [`STUB_TEE`] is.
pub const STUB_LOOP: &str = "GW 91 3 20 0 5 20 0.0015 5 1e-7\n\
     GW 92 3 20 0.0015 5 20.0015 0.0015 5 1e-7\n\
     GW 93 3 20.0015 0.0015 5 20.0000025 0 5 1e-7\n\
     GW 94 1 20.0000025 0 5 20 0 5 1e-7\n";
