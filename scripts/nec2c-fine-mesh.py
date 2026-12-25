#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 Simon Keimer (DC0SK)
"""Write a deck meshed S times finer, every segment reference at the same point (FND-232).

    scripts/nec2c-fine-mesh.py DECK S > FINE.nec

For capturing a nec2c reference at its own converged value rather than at the
subject's mesh. Every GW's segment count is multiplied by S (odd), and every
segment reference k becomes S*k - (S-1)/2: the sub-segment whose midpoint is the
original segment's midpoint, so a gap, a lumped load or a network port stays
where it was.

Only the cards listed in KNOWN are accepted; anything else is refused, never
passed through, because a card this script does not map would silently refer to
a different segment. A plane wave (EX 1, 2, 3) names no segment and passes, one
direction of it: a sweep's rows are a pattern, not a reference. A lumped load on
several segments or a whole wire is one load on each (NEC's rule), so it is written as
one card a segment, each at that segment's centre. Refused too: such a load on a whole
wire of a deck with GR or GX, whose copies may share its tag; a tag-0 reference with a
segment number (an absolute index); and an S that takes a
wire below NEC's thin-wire limit (segment length / radius > 8 without EK, > 2
with it).
"""

import sys

# GS names no segment and scales length and radius alike, so it passes through and
# the thin-wire check on the unscaled GW stays right. GX names none either: its
# copies take tag positions n+j, and S*(n+j) - (S-1)/2 is the centre of the copy's
# j-th segment, so a reference into a copy still maps.
# GR is the same: its copies take tag positions n+j as GX's do.
KNOWN = {"CM", "CE", "GW", "GR", "GS", "GX", "GE", "GN", "EK", "EX", "LD", "NT", "TL", "PT", "FR", "RP", "NE", "NH", "XQ", "EN"}


def fail(msg):
    sys.exit(f"nec2c-fine-mesh: {msg}")


def main():
    if len(sys.argv) != 3:
        fail("usage: nec2c-fine-mesh.py DECK S")
    path, s = sys.argv[1], int(sys.argv[2])
    if s < 1 or s % 2 == 0:
        fail(f"S must be odd and positive, got {s}")
    lines = open(path).read().splitlines()
    cards = [(l.split()[0].upper() if l.split() else "", l) for l in lines]
    extended = any(c == "EK" and (l.split()[1:2] or ["0"])[0] != "-1" for c, l in cards)
    limit = 2.0 if extended else 8.0

    def seg(k):
        k = int(k)
        return str(s * k - (s - 1) // 2) if k > 0 else str(k)

    # Segments a tag has, over all its GW cards.
    count = {}
    for card, line in cards:
        if card == "GW":
            tag, n = map(int, line.split()[1:3])
            count[tag] = count.get(tag, 0) + n

    def one_card_each(f, line):
        """The lumped load `f` as one card for each segment it is on."""
        tag, k1, k2 = map(int, f[2:5])
        if k1 > 0:
            on = [(tag, k) for k in range(k1, k2 + 1)]
        elif any(c in ("GR", "GX") for c, _ in cards):
            fail(f"a lumped load on a whole wire, in a deck whose copies may share its tag: {line!r}")
        elif tag and tag not in count:
            fail(f"no GW has this load's tag: {line!r}")
        else:
            on = [(t, k) for t in ([tag] if tag else count) for k in range(1, count[t] + 1)]
        return [" ".join(["LD", f[1], str(t), seg(k), seg(k), *f[5:]]) for t, k in on]

    out = []
    for card, line in cards:
        f = line.split()
        if not f:
            out.append(line)
            continue
        if card not in KNOWN:
            fail(f"card {card!r} is not mapped: {line!r}")
        if card == "GW":
            tag, n = int(f[1]), int(f[2])
            x1, y1, z1, x2, y2, z2, r = map(float, f[3:10])
            length = ((x2 - x1) ** 2 + (y2 - y1) ** 2 + (z2 - z1) ** 2) ** 0.5
            ratio = length / (n * s) / r
            if ratio <= limit:
                fail(f"tag {tag} at {s}x: segment/radius {ratio:.2f} <= {limit:g} ({'EK' if extended else 'no EK'})")
            f[2] = str(n * s)
        elif card == "EX" and int(f[1]) in (0, 5):
            if int(f[2]) == 0:
                fail(f"a tag-0 source names an absolute segment, which this does not map: {line!r}")
            f[3] = seg(f[3])
        elif card == "EX" and int(f[1]) in (1, 2, 3):
            if any(int(c) > 1 for c in f[2:4]):
                fail(f"an incidence sweep is not one plane wave: {line!r}")
        elif card == "EX":
            fail(f"EX type {f[1]} is not mapped: {line!r}")
        elif card == "LD":
            ld_type, k1, k2 = int(f[1]), int(f[3]), int(f[4])
            if ld_type == -1:
                pass  # cancels every load; names none
            elif k1 == 0 and k2 != 0 or 0 < k2 < k1:
                fail(f"not a segment range: {line!r}")
            elif k1 > 0 and int(f[2]) == 0:
                fail(f"a tag-0 load names absolute segments, which this does not map: {line!r}")
            else:
                f[4] = str(k2 or k1)  # NEC reads a last segment of 0 as the first
                if ld_type in (0, 1, 4):
                    out.extend(one_card_each(f, line))
                    continue
                if k1 > 0:
                    # per-metre or conductivity: the whole of each original segment
                    f[3], f[4] = str(s * (k1 - 1) + 1), str(s * int(f[4]))
        elif card in ("NT", "TL"):
            if int(f[1]) == 0 or int(f[3]) == 0:
                fail(f"a tag-0 port names an absolute segment, which this does not map: {line!r}")
            f[2], f[4] = seg(f[2]), seg(f[4])
        elif card == "PT":
            fail(f"PT is not mapped: {line!r}")
        out.append(" ".join(f))
    print("\n".join(out))


main()
