#!/usr/bin/env python3
"""Agents that build: SoulMCP with SoulEdit, SoulGuard and SoulPlots together on a real server.

usage: SOULEDIT=<souledit.soul> SOULGUARD=<soulguard.soul> SOULPLOTS=<soulplots.soul> building.py [trial]...

Without a word all of them, side by side: builds, alone (SoulEdit without the other two), stops. Builds the
package of SoulMCP first; SKIP_BUILD=1 uses the one in dist/. By starting the servers you accept Minecraft's
EULA (https://aka.ms/MinecraftEULA).
"""

import json
import os
import pathlib
import re
import sys
import time

from agents import Place, until
from project import TARGET
from server import build, trials

NOBODY = "00000000-0000-0000-0000-000000000001"
# Of Anna, up to y 99, and one that has neither owner nor member.
REGIONS = """regions:
  home: {type: cuboid, min: {x: 200, y: -64, z: 200}, max: {x: 209, y: 99, z: 209}, owners: {players: [anna]}}
  room: {type: cuboid, min: {x: 200, y: -64, z: 220}, max: {x: 209, y: 99, z: 229}, parent: house}
  house: {type: global, members: {groups: [friends]}}
  yard: {type: cuboid, min: {x: 220, y: -64, z: 200}, max: {x: 229, y: 99, z: 209}}
"""
# A plot is 20 wide and a road 7. 1;1 lies from 4,4 to 23,23 and is joined with 2;1 behind the road.
PLOTS = {"world;1;1": {"lots": {"1;1": {"owner": NOBODY, "joins": "e"}, "2;1": {"owner": NOBODY, "joins": "w"}}}}
AREA = '[worlds.world]\nplot.size = 20\nworld.gamemode = "none"\n'
# The ground of the flat world is at -61.
GROUND = -60


def begin(name, beside, settings=""):
    """A server with these plugins beside SoulMCP, and what they start with."""
    own = TARGET / "server" / f"building-{name}-files"
    own.mkdir(parents=True, exist_ok=True)
    texts = {
        "souledit/config.toml": settings,
        "soulguard/worlds/world/regions.yml": REGIONS,
        "soulplots/worlds.toml": AREA,
        "soulplots/plots.log": json.dumps({"plots": PLOTS}),
    }
    files = {"plugins": []}
    for word in beside:
        package = pathlib.Path(os.environ.get(word, ""))
        if not package.is_file():
            sys.exit(f"{word} has to name a package\n{__doc__}")
        files["plugins"].append(package.resolve())
    for path, text in texts.items():
        if text and path.split("/")[0].upper() in beside:
            (own / path).parent.mkdir(parents=True, exist_ok=True)
            (own / path).write_text(text)
            files.setdefault(str(pathlib.PurePath("plugins", path).parent), []).append(own / path)
    server = Place()
    server.begin(f"building-{name}", files, "[limits]\ncalls-a-minute = 1000\n")
    server.expect("SoulEdit offers functions", "soulmcp functions souledit", r"souledit\.build . change")
    return server


class Builder:
    """An agent, and what is checked of its answers."""

    def __init__(self, server, name, level="build"):
        self.server, self.agent = server, server.agent(name, level)

    def call(self, what, function, is_right=lambda told: True, /, **given):
        well, told = self.agent.call(f"souledit_{function}", **given)
        if well and told.get("state") == "running":
            _, told = self.agent.call("jobs_wait", job=told["job"], seconds=50)
            well, told = told["state"] == "done", told.get("result", told)
        self.server.check(what, well and is_right(told), str(told)[:900])
        return told

    def refused(self, what, function, pattern, /, **given):
        well, told = self.agent.call(f"souledit_{function}", **given)
        self.server.check(what, not well and re.search(pattern, str(told)), str(told)[:900])

    def counts(self, low, high):
        """How often there is which block."""
        _, told = self.agent.call("world_blocks", **{"from": low, "to": high})
        return told["counts"]

    def has(self, what, low, high, counts):
        there = self.counts(low, high)
        self.server.check(what, there == counts, there)


def box(low, high, pattern, **more):
    return {"shape": "box", "from": low, "to": high, "pattern": pattern} | more


def up(x, z, y=0):
    return [x, GROUND + y, z]


HUT = [
    box(up(100, 100, -1), up(106, 106, -1), "stone_bricks"),
    box(up(100, 100), up(106, 106, 3), "oak_planks", part="walls"),
    {
        "at": up(103, 106),
        "layers": [["D"], ["d"]],
        "legend": {"D": "oak_door[half=lower,facing=north]", "d": "oak_door[half=upper,facing=north]"},
    },
    {"shape": "pyramid", "from": up(99, 99, 4), "to": up(107, 107, 8), "pattern": "bricks"},
    box(up(103, 103), up(103, 103), "lantern"),
]


def builds(name):
    server = begin(name, ["SOULEDIT", "SOULGUARD", "SOULPLOTS"], '[blocks]\ndisallowed = ["tnt"]\n')
    server.expect("land that is there", "forceload add 90 90 140 140", "force loaded")
    ann = Builder(server, "ann")
    check = server.check
    around = (up(95, 95, -4), up(110, 110, 12))
    until(20, lambda: sum(ann.counts(*around).values()) == 16 * 16 * 17)
    before = ann.counts(*around)

    told = ann.call("only looked at", "build", lambda told: told["changed"] == 311 and "preview" in told["text"],
                    world="world", name="hut", steps=HUT, preview=True)  # fmt: skip
    check("a preview changes nothing", ann.counts(*around) == before and "build" not in told, told)
    told = ann.call("a hut in one build", "build", lambda told: told["changed"] == 311, world="world", name="hut", steps=HUT)
    hut = told["build"]
    ann.has("its walls and door", up(100, 106), up(106, 106, 1), {"oak_planks": 12, "oak_door": 2})
    ann.has("its light and room", up(101, 101), up(105, 105, 3), {"air": 99, "lantern": 1})
    ann.has("its roof has a point", up(99, 99, 8), up(107, 107, 8), {"air": 80, "bricks": 1})
    ann.call("in the list", "builds", lambda told: [(b["build"], b["name"], b["changed"]) for b in told["builds"]]
             == [(hut, "hut", 311)], world="world")  # fmt: skip
    ann.call("one undo", "undo", lambda told: told["build"] == hut and told["changed"] == 311, world="world")
    after = ann.counts(*around)
    check("takes all of it back", after == before, (before, after))
    ann.refused("nothing more to undo", "undo", "no such build", world="world")
    ann.call("again", "redo", lambda told: told["changed"] == 311, world="world")

    ben = Builder(server, "ben")
    ben.call("a list of its own", "builds", lambda told: told["builds"] == [], world="world")
    ben.refused("not the work of another", "undo", "no such build", world="world", build=hut)

    ann.refused("a mistake names its step", "build", r"steps\[1\]: .*(no_such|unknown)", world="world", name="x",
                steps=[box(up(0, 0), up(1, 1), "stone"), box(up(0, 0), up(1, 1), "no_such")])  # fmt: skip
    ann.refused("a letter without a meaning", "build", r"steps\[0\]: .*“b” in layer 0, row 0", world="world", name="x",
                steps=[{"at": up(0, 0), "layers": [["ab"]], "legend": {"a": "stone"}}])  # fmt: skip
    ann.refused("no such world", "build", "no world nowhere", world="nowhere", name="x", steps=[box(up(0, 0), up(1, 1), "stone")])
    ann.call("a block nobody may place", "build", lambda told: told["changed"] == 0 and told["left-out"] == 4
             and "do not allow" in told["text"], world="world", name="x", steps=[box(up(120, 120), up(121, 121), "tnt")])  # fmt: skip

    # The region and the plot of others, and the region of nobody.
    seen = ann.call("whose places", "look", world="world", **{"from": up(0, 0), "to": up(230, 230)})
    places = {(p["kind"], p["name"]): (p["owners"], p["left-out"]) for p in seen["places"]}
    expected = {
        ("region", "home"): (["anna"], True),
        ("region", "room"): (["the group friends"], True),
        ("region", "yard"): ([], False),
        ("plot", "1;1"): ([NOBODY.replace("-", "")], True),
    }
    check("each with its owner", places == expected, places)
    ann.call("counts what matches", "look", lambda told: told["blocks"][0] == {"block": "minecraft:bricks", "count": 165}
             and len(told["blocks"]) == 1, world="world", mask="bricks", **{"from": up(99, 99), "to": up(107, 107, 9)})  # fmt: skip

    def left(told):
        return {(one["name"], one["blocks"]) for one in told["owned"]}

    path = box(up(195, 205), up(234, 205), "gravel")
    told = ann.call("leaves out what is somebody's", "build", lambda told: told["changed"] == 30 and told["left-out"] == 10
                    and left(told) == {("home", 10)} and "belongs to somebody" in told["text"],
                    world="world", name="path", steps=[path])  # fmt: skip
    ann.has("nothing there was changed", up(200, 205), up(209, 205), {"air": 10})
    ann.has("but around it, and where nobody owns it", up(210, 205), up(229, 205), {"gravel": 20})
    ann.call("a merged plot with its road", "build", lambda told: told["changed"] == 8 and left(told) == {("1;1", 47)},
             world="world", name="line", steps=[box(up(0, 10), up(54, 10), "glass")])  # fmt: skip

    start = len(server.lines)
    asked = ann.call("asks a person", "build", lambda told: told.get("state") == "waiting for a person",
                     world="world", name="path 2", steps=[path], **{"include-owned": True})  # fmt: skip
    line = server.wait_for('The plugin writes: "', 5, start)
    check("says whose it is", "the region home of anna" in line, line)
    ann.has("nothing until then", up(200, 205), up(209, 205), {"air": 10})
    server.expect("a yes", f"soulmcp yes {asked['job']}", "may go on")
    _, told = ann.agent.call("jobs_wait", job=asked["job"])
    check("builds there after it", told["state"] == "done" and told["result"]["changed"] == 10, told)
    ann.call("an undo keeps out, too", "undo", lambda told: told["changed"] == 0 and left(told) == {("home", 10)}, world="world")

    ann.call("a copy", "copy", lambda told: told["size"] == [9, 10, 9] and told["lowest"] == [-4, 0, -4],
             world="world", clipboard="hut", origin=up(103, 103, -1), **{"from": up(99, 99, -1), "to": up(107, 107, 8)})  # fmt: skip
    ann.call("saves it", "save", lambda told: told["schematic"].startswith("houses/hut"), clipboard="hut", schematic="houses/hut")
    ann.call("finds it", "schematics", lambda told: told["schematics"] == ["houses/hut.schem"], name="HUT")
    asked = ann.call("asks before it replaces a file", "save", lambda told: told.get("state") == "waiting for a person",
                     clipboard="hut", schematic="houses/hut", overwrite=True)  # fmt: skip
    ann.agent.call("jobs_cancel", job=asked["job"])
    ben.call("another one loads it", "load", lambda told: told["size"] == [9, 10, 9], schematic="houses/hut", clipboard="copy")
    ben.call("turned", "build", world="world", name="second hut",
             steps=[{"clipboard": "copy", "at": up(133, 133, -1), "turn": 90, "replace": "!air"}])  # fmt: skip
    ben.has("the door is in the west now", up(130, 133), up(130, 133, 1), {"oak_door": 2})
    ann.refused("no way out of the folder", "load", "", schematic="../config", clipboard="x")
    ann.refused("nor into that of another plugin", "load", "", schematic="own:x", clipboard="x")

    # A key that counts in one world only.
    server.expect("a key for one world", "soulmcp key deny ben soulmcp.world.world", "may no longer")
    ben.refused("a world it may not touch", "build", "no world world", world="world", name="x", steps=[path])
    ben.refused("nor by its id", "look", "no world minecraft:overworld", world="minecraft:overworld", **{"from": up(0, 0), "to": up(1, 1)})
    ben.call("another one", "builds", lambda told: told["builds"] == [], world="world_nether")
    server.stop()
    check("a clean log", not [l for l in server.lines if re.search("panicked|leaked|ERROR", l)], "see the log")
    return server


def alone(name):
    """Without plugins that protect."""
    server = begin(name, ["SOULEDIT"])
    ann = Builder(server, "ann")
    ann.call("builds", "build", lambda told: told["changed"] == 311 and told["owned"] == [], world="world", name="hut", steps=HUT)
    ann.call("looks", "look", lambda told: told["places"] == [], world="world", **{"from": up(99, 99), "to": up(107, 107)})
    server.expect("shut out by SoulMCP", "soulmcp allow-plugin souledit no", "No agent gets functions of souledit")
    server.check("has no function", "souledit_build" not in ann.agent.functions(), ann.agent.functions())
    server.stop()
    return server


def stops(name):
    """`/soulmcp stop` in the middle of a very large build, and jobs that are cancelled."""
    server = begin(name, ["SOULEDIT"], "[api]\nmax-changed-blocks-of-agents = -1\n")
    ann = Builder(server, "ann")
    low, high = up(2000, 2000), up(2399, 2399, 300)
    huge = {"world": "world", "name": "cube", "steps": [box(low, high, "50%stone,50%dirt")]}

    def goes_on():
        well, told = ann.agent.call("souledit_build", **huge)
        server.check("a job after five seconds", well and told.get("state") == "running", told)
        return told["job"]

    def rests(what):
        """That nothing changes any more."""
        at = time.monotonic()
        corners = {"from": low, "to": [low[0] + 399, high[1], low[2] + 399]}
        time.sleep(1)
        first = corner_counts(corners)
        time.sleep(1.5)
        server.check(f"{what}, nothing more happens ({time.monotonic() - at:.1f} s)", corner_counts(corners) == first, "it goes on")

    def corner_counts(corners):
        start = server.say("souledit status")
        time.sleep(0.5)
        return [l for l in server.lines[start:] if re.search(r"soulmcp/ann|chunks", l)]

    job = goes_on()
    ann.agent.call("jobs_cancel", job=job)
    _, told = ann.agent.call("jobs_wait", job=job)
    server.check("cancelled", told["state"] == "not done" and "stopped" in told["why"] and "undo" in told["why"], told)
    ann.call("and taken back", "undo", lambda told: told.get("changed", 1) > 0, world="world")

    goes_on()
    server.expect("the emergency stop", "soulmcp stop", "Stopped")
    rests("a second after the stop")
    server.expect("its end", "soulmcp start", "can connect")
    until(5, server.is_open)
    ann.call("known as stopped", "builds", lambda told: told["builds"][0]["stopped"] and told["builds"][0]["changed"] > 0, world="world")
    ann.call("its undo", "undo", world="world")
    # A village may stand there, but none has bare stone.
    ann.call("nothing is left", "look", lambda told: told["blocks"] == [], world="world", mask="stone",
             **{"from": low, "to": [2399, 0, 2399]})  # fmt: skip
    server.stop()
    return server


if __name__ == "__main__":
    ALL = {trial.__name__: trial for trial in (builds, alone, stops)}
    names = sys.argv[1:] or list(ALL)
    if any(name not in ALL for name in names):
        sys.exit(__doc__)
    build(".", "native")
    trials(lambda name: ALL[name](name), names)
