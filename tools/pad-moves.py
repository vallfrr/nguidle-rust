#!/usr/bin/env python3
"""Judges where the d-pad leads on every page, from the `moves` command of `ngu script` (console mode).

    python tools/pad-moves.py <output of moves> [menu ...]     (menu: details of these menus)

Faults: `side` a control lies straight ahead but the press goes to one that does not; `beside` the press goes to a control that
is not ahead at all (down moves to the button on the right); `skip` a nearer control straight ahead is jumped over.
Presses are counted from the control the page opens on."""
import collections
import sys

DIRS = "udlr"


def ahead(a, b, d):
    """(distance between the facing edges, overlap across the direction) of b seen from a."""
    if d == "u":
        return a[1] - b[3], min(a[2], b[2]) - max(a[0], b[0])
    if d == "d":
        return b[1] - a[3], min(a[2], b[2]) - max(a[0], b[0])
    if d == "l":
        return a[0] - b[2], min(a[3], b[3]) - max(a[1], b[1])
    return b[0] - a[2], min(a[3], b[3]) - max(a[1], b[1])


def read(path):
    menus = collections.defaultdict(list)
    for line in open(path, encoding="utf-8", errors="replace"):
        if line.startswith("[moves] "):
            menu, _, first, kind, rect, to, label, name = line[8:].rstrip("\n").split("|")[:8]
            menus[int(menu)].append((first == "*", kind, [float(v) for v in rect.split(",")], [int(v) for v in to.split(",")], label.strip() or name))
    return menus


def judge(controls):
    faults = []
    for i, (_, _, a, to, label) in enumerate(controls):
        for d, t in zip(DIRS, to):
            seen = {j: ahead(a, c[2], d) for j, c in enumerate(controls) if j != i}
            straight = {j: v[0] for j, v in seen.items() if v[0] >= -4 and v[1] > 3}
            if t < 0:
                if straight:
                    faults.append(("stuck", i, d, min(straight, key=straight.get), t))
                continue
            distance, overlap = seen[t]
            if distance < -4 and (overlap <= 3 or straight):
                faults.append(("beside", i, d, min(straight, key=straight.get) if straight else -1, t))
            elif overlap <= 3 and straight:
                faults.append(("side", i, d, min(straight, key=straight.get), t))
            elif overlap > 3 and straight:
                near = min(straight, key=straight.get)
                if distance - straight[near] > 12:
                    faults.append(("skip", i, d, near, t))
    return faults


def presses(controls):
    start = next((i for i, c in enumerate(controls) if c[0]), 0)
    far, queue = {start: 0}, collections.deque([start])
    while queue:
        at = queue.popleft()
        for t in controls[at][3]:
            if t >= 0 and t not in far:
                far[t] = far[at] + 1
                queue.append(t)
    return start, far


def main():
    menus = read(sys.argv[1])
    wanted = {int(v) for v in sys.argv[2:]}
    total = collections.Counter()
    for menu, controls in sorted(menus.items()):
        faults = judge(controls)
        start, far = presses(controls)
        count = collections.Counter(f[0] for f in faults)
        total.update(count)
        total["controls"] += len(controls)
        if not wanted:
            print(f"menu {menu:2} {len(controls):3} controls, opens on {controls[start][4][:28]!r}, presses mean {sum(far.values()) / max(1, len(far)):.1f} max {max(far.values())}, {dict(count)}")
        elif menu in wanted:
            for i, c in enumerate(controls):
                print(f"  {i:3}{'*' if c[0] else ' '} {far.get(i, '?'):>2} {c[1]:8} {[int(v) for v in c[2]]} {c[3]} {c[4][:40]}")
            for what, i, d, better, t in faults:
                print(f"  {what:6} {controls[i][4][:26]!r} {d} -> {controls[t][4][:26] if t >= 0 else '-'!r}, expected {controls[better][4][:26] if better >= 0 else '-'!r} ({i} {t} {better})")
    print("total", dict(total))


if __name__ == "__main__":
    main()
