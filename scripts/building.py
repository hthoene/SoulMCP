#!/usr/bin/env python3
"""Agents that build: SoulMCP with SoulEdit, SoulGuard and SoulPlots together on a real server.

usage: SOULEDIT=<souledit.soul> SOULGUARD=<soulguard.soul> SOULPLOTS=<soulplots.soul> building.py [trial]...

Without a word all of them, side by side: builds, alone (SoulEdit without the other two), stops, trusts and plots (on
behalf of players), grants (what is refused as WebAssembly without the consent of an admin), bounds (an
area, blocks an hour, biomes and entities). A package can also be the .wasm of
a plugin; LAYER can name a folder with another WebAssembly layer than the server's own. RIGHTS names the
folder of a plugin that lets players claim, clear and flag plots, such as the example `rights` of SoulPlots;
without it plots stops where it needs one. Builds the package of SoulMCP first; SKIP_BUILD=1 uses the one in
dist/. By starting the servers you accept Minecraft's EULA (https://aka.ms/MinecraftEULA).
"""

import json
import os
import pathlib
import re
import sys
import time

import tester
from agents import Place, until
from project import TARGET
from server import build, trials

# The UUID of a player of this name on a server without accounts.
ANNA = "a376cd7d-8191-3fea-9624-ff04d642fcff"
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


# A build that takes far longer than the five seconds after which it is a job, also on a fast machine,
# for a server whose limits let it.
HUGE = "[api]\nmax-changed-blocks-of-agents = -1\n[limits.default]\nmax-volume = -1\n"
WIDE = 800
FREE = "blocks-a-call = 0\nblocks-an-hour = 0\n"


# In the sandbox SoulEdit asks whose a place is, and the other two say what players may do, only if the
# admin lets them.
GRANTS = {
    "souledit": ["plugins.call.soulguard", "plugins.call.soulplots"],
    "soulguard": ["services.provide"],
    "soulplots": ["services.provide"],
}


def begin(name, beside, settings="", limits="", plots=None, grants=GRANTS):
    """A server with these plugins beside SoulMCP, and what they start with."""
    own = TARGET / "server" / f"building-{name}-files"
    own.mkdir(parents=True, exist_ok=True)
    texts = {
        "souledit/config.toml": settings,
        "soulguard/worlds/world/regions.yml": REGIONS,
        "soulplots/worlds.toml": AREA,
        "soulplots/plots.log": json.dumps({"plots": plots or PLOTS}),
    }
    files, homes = {"plugins": []}, {}
    for word in beside:
        package = pathlib.Path(os.environ.get(word, ""))
        if not package.is_file():
            sys.exit(f"{word} has to name a package\n{__doc__}")
        homes[word] = "plugins/wasm" if package.suffix == ".wasm" else "plugins"
        files.setdefault(homes[word], []).append(package.resolve())
    if "plugins/wasm" in files and "LAYER" in os.environ:
        files["plugins/wasm"] += pathlib.Path(os.environ["LAYER"]).iterdir()
    if "SOULPLOTS" in beside and "RIGHTS" in os.environ:
        files["plugins"].append(pathlib.Path(os.environ["RIGHTS"]).resolve())
    if "plugins/wasm" in files:
        lines = [f"{plugin} = {json.dumps(those)}\n" for plugin, those in grants.items()]
        (own / "permissions.toml").write_text("".join(["[grants]\n", *lines]))
        files["plugins/wasm"].append(own / "permissions.toml")
    for path, text in texts.items():
        if text and path.split("/")[0].upper() in beside:
            (own / path).parent.mkdir(parents=True, exist_ok=True)
            (own / path).write_text(text)
            home = homes[path.split("/")[0].upper()]
            files.setdefault(str(pathlib.PurePath(home, path).parent), []).append(own / path)
    server = Place()
    server.begin(f"building-{name}", files, f"[limits]\ncalls-a-minute = 1000\n{limits}")
    if "SOULEDIT" in beside:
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


def has_session(server, player):
    """As WebAssembly SoulEdit reads the session of a player, an operator, some ticks after they have
    come. Until then nothing can be built for them."""
    start = len(player.heard)

    def is_loaded():
        asked = len(player.heard)
        player.send("//size")
        return "still being loaded" not in (player.hears("chat", "SoulEdit", asked) or "still being loaded")

    server.check(f"SoulEdit has the session of {player.name}", until(10, is_loaded), player.heard[start:])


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
    server = begin(name, ["SOULEDIT"], HUGE, FREE)
    ann = Builder(server, "ann")
    huge = {"world": "world", "name": "cube", "steps": [cube()]}

    def goes_on():
        well, told = ann.agent.call("souledit_build", **huge)
        server.check("a job after five seconds", well and told.get("state") == "running", told)
        return told["job"]

    def rests(what):
        """That nothing changes any more."""
        at = time.monotonic()
        time.sleep(1)
        first = progress()
        time.sleep(1.5)
        server.check(f"{what}, nothing more happens ({time.monotonic() - at:.1f} s)", progress() == first, "it goes on")

    def progress():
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
    # One look covers no more than 512 by 512 columns.
    half = WIDE // 2
    for x, z in ((x, z) for x in (2000, 2000 + half) for z in (2000, 2000 + half)):
        ann.call(f"nothing is left at {x}, {z}", "look", lambda told: told["blocks"] == [], world="world", mask="stone",
                 **{"from": up(x, z), "to": [x + half - 1, 0, z + half - 1]})  # fmt: skip
    server.stop()
    return server


def cube():
    return box(up(2000, 2000), up(1999 + WIDE, 1999 + WIDE, 300), "50%stone,50%dirt")


def running(server, agent, **more):
    """The number of a job that builds for several seconds."""
    well, told = agent.call("souledit_build", world="world", name="cube", steps=[cube()], **more)
    server.check("a job after five seconds", well and told.get("state") == "running", told)
    return told["job"]


def ended(server, agent, what, job, pattern):
    """That the job ends soon, and why."""
    start = time.monotonic()
    _, told = agent.call("jobs_wait", job=job, seconds=20)
    took = time.monotonic() - start
    server.check(f"{what} ({took:.1f} s)", took < 5 and re.search(pattern, str(told.get("why"))), told)


def trusts(name):
    """An agent builds on behalf of players: as they could themselves, and only while they want it."""
    server = begin(name, ["SOULEDIT", "SOULGUARD"], HUGE, FREE)
    helper, other = Builder(server, "helper"), Builder(server, "other")
    program, check, expect = tester.build(), server.check, server.expect
    players = {who: tester.Player(program, server, who) for who in ("anna", "Ben")}
    for who, player in players.items():
        check(f"{who} is there", player.hears("health", seconds=30), player.heard[-5:])
        expect(f"{who} is an operator", f"op {who}", "operator|Made")
        has_session(server, player)
    anna, ben = players["anna"], players["Ben"]
    path = {"world": "world", "name": "path", "steps": [box(up(195, 205), up(234, 205), "gravel")]}
    line = (up(195, 205), up(234, 205))

    def trust(player, key="helper"):
        start = len(player.heard)
        player.send(f"/soulmcp trust {key}")
        told = player.hears("chat", "To agree, type", start) or ""
        player.send(told.split("type ")[-1].strip())
        check(f"{player.name} trusts {key}", player.hears("chat", "on your behalf now", start), player.heard[start:])

    helper.refused("nobody has asked it to", "build", "no player anna in the game lets you", **path, **{"for": "anna"})
    # In her name, by a command: it does not know what only her chat shows.
    anna.send("/soulmcp trust helper")
    check("she is asked", anna.hears("chat", "To agree, type"), anna.heard[-5:])
    for line_ in ("trust helper yes", "trust helper"):
        server.say(f"execute as anna run soulmcp {line_}")
    expect("the console cannot say yes", "soulmcp trust helper abcdefgh", "Only a player in the game")
    expect("nobody trusts it yet", "soulmcp trust", "No agent builds on behalf")
    trust(anna)
    expect("the console sees it", "soulmcp trust", "helper builds on behalf of anna")
    other.refused("a key she does not trust", "build", "no player anna", **path, **{"for": "anna"})
    # The yard has no owner, so no player may build there either.
    helper.call("builds in her region", "build", lambda told: told["changed"] == 30
                and [one["name"] for one in told["owned"]] == ["yard"], **path, **{"for": "Anna"})  # fmt: skip
    helper.has("it is there", *line, {"gravel": 30, "air": 10})
    helper.call("not in its own list", "builds", lambda told: told["builds"] == [], world="world")
    start = len(anna.heard)
    anna.send("//undo")
    check("her own undo", anna.hears("chat", "", start), anna.heard[start:])
    check("takes it back", until(5, lambda: helper.counts(*line) == {"air": 40}), helper.counts(*line))

    helper.call("again", "build", lambda told: told["changed"] == 30, **path, **{"for": "anna"})
    helper.call("the agent takes it back for her", "undo", lambda told: told["changed"] == 30, world="world", **{"for": "anna"})
    trust(ben)
    # Ben could build there with the command, since he is an operator. The agent has nothing of that.
    helper.call("not more than a guest for Ben", "build", lambda told: told["changed"] == 20
                and {one["name"] for one in told["owned"]} == {"home", "yard"}, **path, **{"for": "Ben"})  # fmt: skip
    helper.refused("nor with a yes", "build", "only what they may change themself", **path, **{"for": "Ben", "include-owned": True})
    helper.refused("not the work of Ben for anna", "undo", "", world="world", **{"for": "anna"})

    job = running(server, helper.agent, **{"for": "anna"})
    expect("the console ends it", "soulmcp trust helper no", "does not build on behalf of")
    ended(server, helper.agent, "the build ends", job, "does not trust you")
    trust(anna)
    job = running(server, helper.agent, **{"for": "anna"})
    anna.leave()
    ended(server, helper.agent, "it ends when she leaves", job, "left the game|not in the game|stopped")
    helper.refused("and nothing begins any more", "build", "no player anna", **path, **{"for": "anna"})
    anna = tester.Player(program, server, "anna")
    check("she comes back", anna.hears("health", seconds=30), anna.heard[-5:])
    helper.refused("it does not come back with her", "build", "no player anna", **path, **{"for": "anna"})
    anna.leave()
    log = "".join(file.read_text() for file in (server.folder / "plugins/soulmcp/log").glob("*.jsonl"))
    lines = [json.loads(line) for line in log.splitlines()]
    named = [one for one in lines if one.get("for") == "anna" and one["key"] == "helper" and one["what"] == "done"]
    check("the log names both", len(named) >= 3, lines[-5:])
    said = [one["why"] for one in lines if one["function"] == "trust"]
    check("and who trusts whom", len(said) == 6 and said[-1].startswith("does not build on behalf of anna"), said)
    server.stop()
    check("a clean log", not [l for l in server.lines if re.search("panicked|leaked|ERROR", l)], "see the log")
    return server


def plots(name):
    """On behalf of a player in a world of plots: their own plots and nothing else, although they are an operator."""
    own = {"world;3;3": {"lots": {"3;3": {"owner": ANNA, "joins": ""}}}, "world;1;3": {"lots": {"1;3": {"owner": NOBODY, "joins": ""}}}}
    server = begin(name, ["SOULEDIT", "SOULPLOTS"], plots=PLOTS | own)
    helper, check, expect = Builder(server, "helper"), server.check, server.expect
    anna = tester.Player(tester.build(), server, "anna")
    check("anna is there", anna.hears("health", seconds=30), anna.heard[-5:])
    expect("she is an operator", "op anna", "operator")
    has_session(server, anna)
    expect("the agent may use the functions for plots", "soulmcp key allow helper soulplots.*", "helper may use")

    def trust():
        start = len(anna.heard)
        anna.send("/soulmcp trust helper")
        anna.send((anna.hears("chat", "To agree, type", start) or "").split("type ")[-1].strip())
        check("she trusts it", anna.hears("chat", "on your behalf now", start), anna.heard[start:])

    def plot(function, of="anna", **given):
        well, told = helper.agent.call(f"soulplots_{function}", area="world", **given, **({"for": of} if of else {}))
        return well, told

    def finish(told, answer="yes"):
        """What comes of a question, once the console has answered it."""
        check("a person is asked", told.get("state") == "waiting for a person", told)
        server.say(f"soulmcp {answer} {told['job']}")
        return helper.agent.call("jobs_wait", job=told["job"], seconds=30)[1]

    def owners(id_):
        return helper.agent.call("soulplots_plot", area="world", plot=id_)[1]["plot"]["owners"]

    trust()
    known = lambda: helper.agent.call("soulplots_plot", area="world", plot="3;3")[0]  # noqa: E731
    check("the plots are read", until(20, known), "never")
    # Over the plots 1;3, 2;3 and 3;3, which is hers, from 58 to 77, and the roads between them.
    line = {"world": "world", "name": "line", "steps": [box(up(4, 60), up(80, 60), "glass")]}
    helper.call("her plot only", "build", lambda told: told["changed"] == 20 and told["left-out"] == 57, **line, **{"for": "anna"})
    helper.has("the whole of it", up(58, 60), up(77, 60), {"glass": 20})

    if "RIGHTS" not in os.environ:
        print("no RIGHTS: what players do with plots themselves is not tried")
        server.stop()
        return server
    well, told = plot("claim", plot="4;4")
    check("a plot is claimed for her", well and owners("4;4") == ["anna"], told)
    well, told = plot("claim", plot="1;3")
    check("not one that is taken", not well and owners("1;3") != ["anna"], told)
    well, told = plot("change", plot="3;3", flags={"use": "stone"})
    check("a flag of her plot", well and told["changed"], told)
    well, told = plot("change", plot="1;3", flags={"use": "stone"})
    check("not of another's, although she is an operator", not well, told)
    well, told = plot("clear", plot="1;3")
    if well:
        told = finish(told)
        well = told["state"] == "done"
    check("nor is it cleared", not well, told)
    _, told = plot("clear", plot="3;3")
    told = finish(told)
    check("her own is cleared", told["state"] == "done", told)
    there = helper.counts(up(58, 60), up(77, 60))
    check("nothing is left on it", "glass" not in there, there)

    helper.call("she builds again", "build", lambda told: told["changed"] == 20, **line, **{"for": "anna"})
    _, told = plot("clear", plot="3;3")
    anna.send("/soulmcp trust helper no")
    check("she takes it back", until(5, lambda: any("No agent builds" in l for l in said(server, "soulmcp trust"))), "still there")
    told = finish(told)
    check("a yes comes too late", told["state"] != "done", told)
    helper.has("what she built stays", up(58, 60), up(77, 60), {"glass": 20})
    well, told = plot("claim", plot="5;5")
    check("nothing begins", not well and "no player anna" in str(told), told)
    trust()
    _, told = plot("clear", plot="3;3")
    anna.leave()
    check("she has left", until(5, lambda: any("No agent builds" in l for l in said(server, "soulmcp trust"))), "still there")
    told = finish(told)
    check("nor does a yes help after that", told["state"] != "done", told)
    helper.has("it still stays", up(58, 60), up(77, 60), {"glass": 20})
    server.stop()
    check("a clean log", not [l for l in server.lines if re.search("panicked|leaked|ERROR", l)], "see the log")
    return server


def said(server, line):
    """What the console says to a line."""
    start = server.say(line)
    time.sleep(0.3)
    return server.lines[start:]


def grants(name):
    """As WebAssembly without the consent of an admin: nothing is built in the places of others, and the
    agent reads what is missing."""
    kinds = {word: pathlib.Path(os.environ.get(word, "")).suffix == ".wasm" for word in ("SOULEDIT", "SOULGUARD", "SOULPLOTS")}
    # The whole world has plots, and hers holds the region home.
    own = {"world;8;8": {"lots": {"8;8": {"owner": ANNA, "joins": ""}}}}
    server = begin(name, list(kinds), plots=PLOTS | own, grants={})
    helper, check, expect = Builder(server, "helper"), server.check, server.expect
    anna = tester.Player(tester.build(), server, "anna")
    check("anna is there", anna.hears("health", seconds=30), anna.heard[-5:])
    expect("she may use the commands", "op anna", "operator")
    start = len(anna.heard)
    anna.send("/soulmcp trust helper")
    anna.send((anna.hears("chat", "To agree, type", start) or "").split("type ")[-1].strip())
    check("she trusts it", anna.hears("chat", "on your behalf now", start), anna.heard[start:])
    has_session(server, anna)
    # Over the regions home and yard, and over the plots 1;1 and 2;1 of somebody else.
    path = {"world": "world", "name": "path", "steps": [box(up(195, 205), up(234, 205), "gravel")]}
    line = {"world": "world", "name": "line", "steps": [box(up(4, 10), up(60, 10), "glass")]}
    lands = {"path": (path, up(195, 205), up(234, 205)), "line": (line, up(4, 10), up(60, 10))}

    def tried(what, right):
        """What becomes of both, for nobody and for anna; none of it stays."""
        for land, (build_, low, high) in lands.items():
            for whom in ({}, {"for": "anna"}):
                well, told = helper.agent.call("souledit_build", **build_, **whom)
                check(f"{what}: {land} {whom or 'for nobody'}", right(land, whom, well, told), str(told)[:700])
                if well:
                    helper.agent.call("souledit_undo", world="world", **whom)
                there = helper.counts(low, high)
                # Nothing at all if nobody has been there.
                check(f"{what}: nothing is left of it", set(there) <= {"air"}, there)

    def refused(grant, well, told):
        return not well and f"/wasm grant {grant}" in str(told)

    def without(land, whom, well, told):
        other = "soulguard" if land == "path" else "soulplots"
        if kinds["SOULEDIT"] and kinds[other.upper()]:
            return refused("souledit plugins.call.", well, told)
        return refused(f"{other} services.provide", well, told) if whom else well

    if kinds["SOULEDIT"] or kinds["SOULGUARD"] or kinds["SOULPLOTS"]:
        tried("without a grant", without)
    # As the refusals say. Each plugin starts anew with it.
    for plugin, those in GRANTS.items():
        for grant in those if kinds[plugin.upper()] else []:
            expect(f"a grant for {plugin}", f"wasm grant {plugin} {grant}", "(?i)grant|may")

    def both():
        """Whether it builds for her over both lands, once all of them are there again."""
        told = [helper.agent.call("souledit_build", **build_, **{"for": "anna"}) for build_, _, _ in lands.values()]
        return all(well for well, _ in told) or time.sleep(1)

    check("with them it builds", until(30, both), "it does not")
    helper.has("in her plot with her region, and not beside it", *lands["path"][1:], {"gravel": 18, "air": 22})
    there = helper.counts(*lands["line"][1:])
    check("and not in the plot of somebody else", there.get("glass", 0) == 0, there)
    server.stop()
    return server


def bounds(name):
    """A key with an area and few blocks an hour, and builds with biomes and entities."""
    server = begin(name, ["SOULEDIT"], HUGE, FREE)
    ann = Builder(server, "ann", "build")
    check, expect = server.check, server.expect
    expect("land that is there", "forceload add 90 90 140 140", "force loaded")
    line = {"world": "world", "name": "line", "steps": [box(up(100, 100), up(119, 100), "stone")]}

    expect("an area", "soulmcp key area ann world 110,-64,90 140,100,140", "only within 110 -64 90 to 140 100 140 in world")
    ann.call("builds only in it", "build", lambda told: told["changed"] == 10 and told["left-out"] == 10
             and "outside" in told["text"], **line)  # fmt: skip
    ann.has("nothing outside", up(100, 100), up(109, 100), {"air": 10})
    well, told = ann.agent.call("world_put_block", world="world", position=up(109, 100), block="stone")
    check("no single block outside", not well and "only build within" in str(told), told)
    well, told = ann.agent.call("world_put_block", world="world", position=up(110, 101), block="stone")
    check("one inside", well, told)
    well, told = ann.agent.call("entities_spawn", world="world", position=up(100, 101), kind="cow")
    check("no animal outside", not well and "only build within" in str(told), told)
    ann.refused("nor in another world", "build", "", world="world_nether", name="x", steps=line["steps"])
    ann.call("undo keeps to it, too", "undo", lambda told: told["changed"] == 10, world="world")
    ann.call("a build", "build", lambda told: told["changed"] == 10, **line)
    expect("the area moves", "soulmcp key area ann world 0,-64,0 105,100,140", "only within")
    ann.call("what lies outside now stays", "undo", lambda told: told["changed"] == 0, world="world")
    ann.has("it is still there", up(110, 100), up(119, 100), {"stone": 10})
    expect("a very large area", "soulmcp key area ann world 0,-64,0 3000,300,3000", "only within")
    job = running(server, ann.agent)
    expect("it is made smaller", "soulmcp key area ann world 0,-64,0 200,300,200", "only within")
    ended(server, ann.agent, "the build ends", job, "may not do this any more")
    expect("no area", "soulmcp key area ann off", "all of its worlds again")

    biome = up(130, 130)
    where = " ".join(map(str, biome))
    ann.call("a biome", "build", lambda told: told["changed"] > 0 or "biome" in told["text"], world="world", name="b",
             steps=[{"shape": "box", "from": up(128, 128), "to": up(135, 135, 3), "biome": "desert"}])  # fmt: skip
    expect("it is a desert", f"execute if biome {where} minecraft:desert", "passed")
    ann.call("its undo", "undo", world="world")
    expect("it is none any more", f"execute unless biome {where} minecraft:desert", "passed")
    server.say("summon armor_stand 120.5 -60 120.5")
    there = "execute if entity @e[type=armor_stand,x={},y=-60,z=120,dx=0,dy=1,dz=0]".format
    expect("somebody to copy", there(120), "passed")
    box_ = {"from": up(119, 119), "to": up(121, 121, 2)}
    ann.call("a copy with entities", "copy", world="world", clipboard="c", origin=up(120, 120), entities=True, biomes=True, **box_)
    ann.call("put elsewhere", "build", world="world", name="c",
             steps=[{"clipboard": "c", "at": up(130, 120), "entities": True, "biomes": True}])  # fmt: skip
    expect("they came along", there(130), "passed")
    ann.call("taken back", "undo", world="world")
    expect("they are gone", there(130).replace(" if ", " unless "), "passed")
    expect("the first one stays", there(120), "passed")

    bea = Builder(server, "bea", "build")
    expect("few blocks an hour", "soulmcp key limit bea blocks-an-hour 45", "changed")
    line["steps"] = [box(up(100, 110), up(119, 110), "stone")]
    bea.call("a first build", "build", lambda told: told["changed"] == 20, **line)
    bea.call("its undo counts", "undo", lambda told: told["changed"] == 20, world="world")
    bea.refused("the third is too large", "redo", "only 5 blocks more", world="world")
    line["steps"] = [box(up(100, 110), up(104, 110), "stone")]
    bea.call("a small one fits", "build", lambda told: told["changed"] == 5, **line)
    bea.refused("then no undo either", "undo", "the 45 blocks it may within an hour", world="world")
    _, told = bea.agent.call("me")
    check("it knows", told["blocks-left"] == 0 and told["limits"]["blocks-an-hour"] == 45, told)
    server.stop()
    check("a clean log", not [l for l in server.lines if re.search("panicked|leaked|ERROR", l)], "see the log")
    return server


if __name__ == "__main__":
    ALL = {trial.__name__: trial for trial in (builds, alone, stops, trusts, plots, grants, bounds)}
    names = sys.argv[1:] or list(ALL)
    if any(name not in ALL for name in names):
        sys.exit(__doc__)
    build(".", "native")
    trials(lambda name: ALL[name](name), names)
