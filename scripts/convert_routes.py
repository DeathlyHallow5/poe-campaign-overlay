#!/usr/bin/env python3
"""Convert exile-leveling route files (MIT, HeartofPhos) into route.json for the overlay.

Usage: python3 scripts/convert_routes.py
Reads  third_party/exile-leveling/{routes/*.txt, areas.json, quests.json}
Writes src/data/route.json and src/data/areas.json
"""
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ru_text import translate  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
MISSING = set()


def text_seg(v):
    seg = {"t": "text", "v": v}
    ru = translate(v)
    if ru is None:
        MISSING.add(v.strip())
    else:
        seg["ru"] = ru
    return seg
SRC = ROOT / "third_party" / "exile-leveling"
OUT = ROOT / "src" / "data"

areas = json.loads((SRC / "areas.json").read_text(encoding="utf-8"))
quests = json.loads((SRC / "quests.json").read_text(encoding="utf-8"))

DIRS = {0: "↑", 45: "↗", 90: "→", 135: "↘", 180: "↓", 225: "↙", 270: "←", 315: "↖"}
FRAG = re.compile(r"\{([a-z_]+)((?:\|[^{}|]*)*)\}")


def area_name(area_id):
    a = areas.get(area_id)
    return a["name"] if a else area_id


def render(line, ctx):
    """Turn a route line into segments + optional target area id."""
    segments = []
    target = None
    pos = 0
    for m in FRAG.finditer(line):
        if m.start() > pos:
            segments.append(text_seg(line[pos:m.start()]))
        kind = m.group(1)
        params = [p for p in m.group(2).split("|")[1:]]
        seg = None
        if kind in ("kill", "arena", "quest_text", "generic", "copy", "reward_quest"):
            seg = {"t": kind, "v": params[0] if params else ""}
        elif kind == "reward_vendor":
            seg = {"t": "generic", "v": params[0] if params else ""}
        elif kind in ("enter", "area"):
            aid = params[0]
            seg = {"t": "area", "v": area_name(aid), "id": aid}
            if kind == "enter":
                target = aid
                ctx["area"] = aid
        elif kind == "waypoint":
            if params:
                aid = params[0]
                seg = {"t": "waypoint", "v": "Waypoint ➞ " + area_name(aid), "id": aid}
                target = aid
                ctx["area"] = aid
            else:
                seg = {"t": "waypoint", "v": "Waypoint"}
        elif kind == "waypoint_get":
            seg = {"t": "waypoint", "v": "Waypoint (активируй)"}
        elif kind == "logout":
            town = None
            cur = areas.get(ctx.get("area") or "")
            if cur:
                town = cur["id"] if cur.get("is_town_area") else cur.get("parent_town_area_id")
            seg = {"t": "logout", "v": "Logout ➞ " + area_name(town) if town else "Logout"}
            if town:
                target = town
                ctx["area"] = town
        elif kind == "portal":
            seg = {"t": "portal", "v": "Портал: поставь" if params and params[0] == "set" else "Портал: используй"}
        elif kind == "quest":
            q = quests.get(params[0])
            seg = {"t": "quest", "v": q["name"] if q else params[0]}
        elif kind == "trial":
            seg = {"t": "trial", "v": "Испытание Восхождения (Trial)"}
        elif kind == "ascend":
            seg = {"t": "trial", "v": "Лабиринт (" + (params[0] if params else "normal") + ")"}
        elif kind == "crafting":
            seg = {"t": "generic", "v": "рецепт крафта"}
        elif kind == "dir":
            try:
                seg = {"t": "dir", "v": DIRS.get(int(params[0]) % 360, "?")}
            except ValueError:
                seg = {"t": "dir", "v": "?"}
        else:
            seg = {"t": "text", "v": m.group(0)}
        segments.append(seg)
        pos = m.end()
    if pos < len(line):
        segments.append(text_seg(line[pos:]))
    return segments, target


def convert():
    steps = []
    sections = []
    ctx = {"area": "1_1_1"}
    for act in range(1, 11):
        text = (SRC / "routes" / f"act-{act}.txt").read_text(encoding="utf-8")
        cond_stack = []  # list of (name, positive)
        for raw in text.splitlines():
            line = raw.strip()
            if not line:
                continue
            if line.startswith("#section"):
                sections.append({"title": line[len("#section"):].strip(), "act": act, "start": len(steps)})
                continue
            if line.startswith("#ifdef"):
                cond_stack.append((line.split()[1], True))
                continue
            if line.startswith("#ifndef"):
                cond_stack.append((line.split()[1], False))
                continue
            if line.startswith("#endif"):
                if cond_stack:
                    cond_stack.pop()
                continue
            if line.startswith("#sub"):
                if steps:
                    segs, _ = render(line[len("#sub"):].strip(), dict(ctx))
                    steps[-1]["tips"].append(segs)
                continue
            # strip trailing annotation comments like "  #Lioneye's Watch"
            line = re.sub(r"\s+#[^{}]*$", "", line)
            segs, target = render(line, ctx)
            step = {"act": act, "segments": segs, "tips": []}
            if target:
                step["target"] = target
            if cond_stack:
                step["when"] = [{"flag": n, "is": p} for n, p in cond_stack]
            steps.append(step)
    for i, s in enumerate(steps):
        s["i"] = i
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "route.json").write_text(json.dumps({"sections": sections, "steps": steps}, ensure_ascii=False, indent=1), encoding="utf-8")
    slim = {k: {"name": v["name"], "act": v["act"], "level": v["level"], "town": v["is_town_area"]} for k, v in areas.items()}
    (OUT / "areas.json").write_text(json.dumps(slim, ensure_ascii=False), encoding="utf-8")
    print(f"steps={len(steps)} sections={len(sections)} areas={len(slim)}")
    if MISSING:
        print("untranslated:", sorted(MISSING))


if __name__ == "__main__":
    convert()
