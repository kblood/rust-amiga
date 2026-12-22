"""Cuts the lanes round one place out of the city's graph.json and leaves out what the traffic rules do not read.

usage: python cut-lanes.py graph.json X0 Z0 X1 Z1 lanes.json     (metres; junctions in this rectangle are kept)
"""
import json
import sys

source, x0, z0, x1, z1, target = sys.argv[1:]
city = json.load(open(source, encoding="utf-8"))
inside = lambda j: float(x0) <= j["x"] <= float(x1) and float(z0) <= j["z"] <= float(z1)
junctions = [j for j in city["intersections"] if inside(j)]
ends = {lane for j in junctions for lane in j["incoming"]}
begins = {lane for j in junctions for lane in j["outgoing"]}
lanes = {l["id"]: l for l in city["lanes"] if l["kind"] == "lane" and l["id"] in ends & begins}
connectors = [l for l in city["lanes"] if l["kind"] != "lane"]
while True:
    # Nobody may come to an end from which no way goes on.
    start, end = {l["from"]: i for i, l in lanes.items()}, {l["to"]: i for i, l in lanes.items()}
    ways = [c for c in connectors if c["from"] in end and c["to"] in start]
    left = {end[c["from"]] for c in ways}
    if len(left) == len(lanes):
        break
    lanes = {i: l for i, l in lanes.items() if i in left}

names = {}
short = lambda name: names.setdefault(name, f"{len(names):x}")
point = lambda p: [p["x"], p["z"]] if isinstance(p, dict) else p
KEEP = ("speedLimit", "class", "laneIndex", "district", "turn", "uTurn", "laneShift", "control")


def lane(l):
    out = {"id": l["id"], "kind": l["kind"], "from": short(l["from"]), "to": short(l["to"])}
    if l["kind"] == "lane":
        out |= {"path": [point(p) for p in l["path"]], "link": l["link"]}
    return out | {k: point(l[k]) if k == "control" else l[k] for k in KEEP if l.get(k)}


keep = lambda j: {"id": j["id"], "x": j["x"], "z": j["z"], "mode": j["mode"], "incoming": [i for i in j["incoming"] if i in lanes]}
junctions = [j for j in map(keep, junctions) if j["incoming"]]
known = {j["id"] for j in junctions}
walks = [w for w in city["walk"]["edges"] if w.get("kind") == "crossing" and w.get("junction") in known]
spots = {s for w in walks for s in (w["a"], w["b"])}
nodes = [{k: n[k] for k in ("id", "x", "z")} for n in city["walk"]["nodes"] if n["id"] in spots]
walks = [{k: w[k] for k in ("kind", "junction", "controlled", "a", "b") if k in w} for w in walks]
# In the order of the city's file, which decides the numbers of the lanes.
text = json.dumps({"lanes": [lane(l) for l in [*lanes.values(), *ways]], "intersections": junctions, "walk": {"nodes": nodes, "edges": walks}},
                  separators=(",", ":"))
open(target, "w", encoding="utf-8", newline="\n").write(text + "\n")
print(f"{len(lanes)} lanes, {len(ways)} ways through {len(junctions)} junctions, {len(walks)} crossings, {len(text)} bytes")
