// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Simon Keimer (DC0SK)
//
// The completion counter of the device Hallén solve (FND-420). The solve is
// split into GPU jobs of bounded work; each job ends with one invocation of this
// kernel, and the last job copies the count back beside the solution. A count
// short of the plan means a job never ran to its end — the driver reset the GPU
// under it, say — and the solution is not to be read as an answer.

@group(0) @binding(0) var<storage, read_write> ticks: array<u32>;

@compute @workgroup_size(1)
fn cs_tick() {
    ticks[0] = ticks[0] + 1u;
}
