#!/usr/bin/env python3
"""All plugins of the family on one server, to find what only shows when they are together.

usage: PLUGINS=<folder with the other .soul files> together.py [trial]...

The folder has souledit, soulguard, soulplots, soulworlds and soulpanel. Without a word all trials: starts,
edits (over a region and a plot, by a player and by an agent), worlds (made, cloned, deleted and brought back
with all that belongs to them), histories (what SoulEdit can undo in a world that
comes back, under its old name and others), flies (what world, region and plot say of flight and game mode), pages (a
change on the pages of each plugin), killed (in the middle of work of several plugins), reloads (each plugin
while the others go on), costs (tick, processor and memory without players). TOGETHER_AT_ONCE says how many servers run side by side, 3 without it. Builds the
package of SoulMCP first; SKIP_BUILD=1 uses the one in dist/. By starting the servers you accept Minecraft's
EULA (https://aka.ms/MinecraftEULA).
"""

import json
import os
import pathlib
import re
import sys
import threading
import time

import tester
from agents import Place, until
from building import ANNA, HUGE, NOBODY, Builder, box, running, up
from project import TARGET
from server import build, trials

# The plugin for permissions of SoulPanel's trials, if the folder has it.
RIGHTS = "warden"
OTHERS = ("souledit", "soulguard", "soulplots", "soulworlds", "soulpanel")
AREA = """[worlds.world]
plot.size = 20
world.gamemode = "none"
[worlds."arena:yard"]
plot.size = 20
world.gamemode = "none"
generator.type = "partial"
generator.min = "1;1"
generator.max = "3;1"
"""
# A plot is 20 wide and a road 7: 1;1 lies from 4,4 to 23,23.
REGIONS = """regions:
  home: {type: cuboid, min: {x: 60, y: -64, z: 0}, max: {x: 69, y: 99, z: 9}, owners: {players: [anna]}}
  shed: {type: cuboid, min: {x: 45, y: -64, z: 0}, max: {x: 54, y: 99, z: 9}, owners: {players: [anna]}}
"""
PLOTS = {"world;1;1": {"owner": NOBODY}, "world;3;1": {"owner": ANNA}}
# So that nothing asks and nothing hides what is said twice.
TEXTS = {
    "souledit/config.toml": HUGE,
    "soulguard/worlds/world/regions.yml": REGIONS,
    "soulplots/config.toml": "messages.repeat-after-ms = 0\n",
    "soulplots/worlds.toml": AREA,
    "soulplots/plots.log": json.dumps({"plots": PLOTS}),
    "soulworlds/config.toml": "command.confirm-mode = 'disable_console'\n",
}
TURNS = threading.Semaphore(int(os.environ.get("TOGETHER_AT_ONCE", 3)))


def packages():
    folder = pathlib.Path(os.environ.get("PLUGINS", ""))
    found = [folder / f"{name}.soul" for name in OTHERS]
    if missing := [str(one) for one in found if not one.is_file()]:
        sys.exit(f"missing: {', '.join(missing)}\n{__doc__}")
    found += [one for one in [folder / f"{RIGHTS}.soul"] if one.is_file()]
    return [one.resolve() for one in found]


class Family:
    """A server with all of them, and an agent."""

    def __init__(self, name):
        own = TARGET / "server" / f"together-{name}-files"
        files = {"plugins": packages()}
        for path, text in TEXTS.items():
            (own / path).parent.mkdir(parents=True, exist_ok=True)
            (own / path).write_text(text)
            files.setdefault(str(pathlib.PurePath("plugins", path).parent), []).append(own / path)
        self.names = [one.stem for one in packages()]
        self.server = server = Place()
        server.begin(f"together-{name}", files, "[limits]\ncalls-a-minute = 0\nblocks-a-call = 0\nblocks-an-hour = 0\n")
        self.check, self.expect, self.plugins = server.check, server.expect, server.folder / "plugins"
        self.builder = Builder(server, "helper", "full")
        self.agent = self.builder.agent
        self.heard = []

    def ready(self):
        self.expect("the plots are read", "plot area info world", "world")
        self.expect("the ground is there", "forceload add 0 0 80 30", "force loaded|marked")

    def join(self, name):
        player = tester.Player(tester.build(), self.server, name)
        self.check(f"{name} is there", player.hears("health", seconds=30), player.heard[-5:])
        return player

    def reads(self, player, line, text, seconds=15):
        """Types a line and waits for an answer."""
        start = len(player.heard)
        player.send(line)
        told = player.hears("chat", text, start, seconds)
        self.check(f"{player.name}: {line}", told, player.heard[start:][-12:])
        return told or ""

    def do(self, line, pattern, seconds=15):
        """A command that is typed once. SoulPlots refuses for a moment while it changes something there."""
        busy, end = "Plots there are being changed", time.monotonic() + seconds
        while busy in (told := self.server.wait_for(f"{pattern}|{busy}", seconds, self.server.say(line))):
            if time.monotonic() > end:
                break
            time.sleep(0.3)
        self.check(line, busy not in told, told)

    def passes(self, condition):
        start = self.server.say(f"execute {condition}")
        return "passed" in self.server.wait_for("Test (passed|failed)", 15, start)

    def becomes(self, what, is_so, seconds=15):
        self.check(what, until(seconds, is_so), "not in time")

    def regions(self, world):
        start = self.server.say(f"rg list -w {world}")
        self.server.wait_for(r"\[soulguard\]", 15, start)
        time.sleep(0.2)
        said = "\n".join(self.server.lines[start:])
        return [name for name in ("yard", "fresh") if name in said]

    def owners(self, world):
        told = self.agent.call("soulplots_plots", area=world if world == "world" else f"{world}:yard")
        return told[1] if not told[0] else sorted(one["plot"] for one in told[1]["plots"])

    def has(self, world, regions, plots):
        def now():
            return self.regions(world), self.owners(world)

        self.check(f"{world} has {regions} and {plots}", until(10, lambda: now() == (regions, plots)), now())

    def over(self):
        """The end, and what all of them have written since the first start."""
        self.server.stop()
        said = (self.server.folder / "console.log").read_text().splitlines()
        # The server says so after a kill, and before it has saved all for the first time.
        known = r"The previous run|level.dat_old are missing|a new (?:generator soulplots|chunk populator) takes effect after|OFFLINE/INSECURE|offline mode|taken already: /; \(souledit"
        bad = [l for l in said if re.search("panicked|leaked|ERROR|WARN", l) and not re.search(known, l)]
        self.check("a clean log", not bad, "\n".join(bad[:20]))
        return self.server


def starts(name):
    family = Family(name)
    family.ready()
    for number in range(2):
        family.server.stop()
        began = time.monotonic()
        family.server.go_on()
        family.check(f"start {number + 2} in {time.monotonic() - began:.1f} s", True, "")
        for plugin in ("souledit", "soulguard", "plot plugin", "soulworlds version", "soulmcp version"):
            line = plugin if " " in plugin else f"{plugin} version"
            family.expect("answers", line, "Soulshale 0")
    family.expect("SoulPanel knows them", "soulpanel status", "souledit.*soulguard.*soulplots.*soulworlds")
    return family.over()


def edits(name):
    """From the plot of somebody else over a road, a plot and a region of Anna's to free land."""
    family = Family(name)
    family.ready()
    check, builder, server = family.check, family.builder, family.server
    low, high = up(0, 5), up(79, 5)
    line = {"world": "world", "name": "line", "steps": [box(low, high, "glass")]}
    # The plots 1;1 and 3;1 with 20 each, on which the region home lies, and the region shed with 10.
    told = builder.call("an agent leaves out what is somebody's", "build", lambda told: told["left-out"] == 50, **line)
    check("and names it", {one["name"] for one in told["owned"]} >= {"1;1", "3;1", "shed"}, told)
    builder.has("there is nothing", low, high, {"air": 50, "glass": 30})
    builder.call("its undo", "undo", lambda told: told["changed"] == 30, world="world")
    builder.has("all as before", low, high, {"air": 80})

    anna, ben = family.join("anna"), family.join("Ben")
    family.expect("an operator", "op anna", "operator")
    if RIGHTS not in family.names:
        print("no warden.soul: what a player without all rights edits is not tried")
        family.expect("an operator", "op Ben", "operator")
    for node in ("selection.pos", "region.set", "history.undo") if RIGHTS in family.names else ():
        family.expect("a right", f"warden allow Ben souledit.{node}", "warden: allow")
    # Of Ben's plot from 31 to 50 the last six blocks are in the region of Anna.
    family.expect("a plot for Ben", "plot world;2;1 setowner Ben", "Ben")
    ben.send("//pos1 0,-60,5")
    family.reads(ben, "//pos2 79,-60,5", "Second point")
    told = family.reads(ben, "//set glass", "changed")
    there = builder.counts(low, high)
    if RIGHTS in family.names:
        check("Ben changes what is Ben's in both plugins", there == {"air": 66, "glass": 14}, (told, there))
    check("and reads that the rest stays", ben.hears("chat", "66 blocks were left out"), ben.heard[-4:])
    family.reads(ben, "//undo", "»")
    family.becomes("Ben's undo", lambda: builder.counts(low, high) == {"air": 80})

    # As somebody without all rights: the agent builds for Anna, who may in her own places.
    start = len(anna.heard)
    anna.send("/soulmcp trust helper")
    anna.send((anna.hears("chat", "To agree, type", start) or "").split("type ")[-1].strip())
    check("anna trusts it", anna.hears("chat", "on your behalf now", start), anna.heard[start:])
    told = builder.call("for anna in her plot and region", "build", lambda told: told["changed"] == 20, **line, **{"for": "anna"})
    family.reads(anna, "//undo", "»")
    family.becomes("anna's undo", lambda: builder.counts(low, high) == {"air": 80})
    for player in (anna, ben):
        player.leave()
    server.expect("SoulGuard goes on", "rg info -w world home", "home")
    return family.over()


def worlds(name):
    """What belongs to a world stays with it, whatever happens to its name."""
    family = Family(name)
    family.ready()
    do, has = family.do, family.has

    def fill(world, region, plot):
        do(f"rg define -w {world} -b 60,-64,0,69,99,9 {region}", f"{region} is a region now")
        do(f"plot {world}:yard;{plot} setowner {NOBODY}", "owner|belongs")

    def edit(world, block):
        do(f"execute in minecraft:{world} run forceload add 0 0 90 30", "force loaded|marked|No chunks")
        steps = [box(up(75, 5), up(79, 9), block)]
        family.builder.call(f"an agent builds in {world}", "build", lambda told: told["changed"] == 25, world=world, name=block, steps=steps)

    do("worlds create arena normal --world-type flat", "arena is ready")
    fill("arena", "yard", "1;1")
    edit("arena", "gold_block")
    has("arena", ["yard"], ["1;1"])
    do("worlds clone arena twin", "twin is there")
    has("twin", ["yard"], ["1;1"])
    family.becomes("the copy has the blocks", lambda: family.passes("in minecraft:twin if block 75 -60 5 gold_block"))
    family.builder.refused("but not the history", "undo", "no such build", world="twin")
    do("worlds delete arena", "arena is deleted")
    do("worlds create arena normal --world-type flat", "arena is ready")
    has("arena", [], [])
    family.builder.refused("nothing to undo in the new one", "undo", "no such build", world="arena")
    fill("arena", "fresh", "2;1")
    edit("arena", "iron_block")
    family.server.stop()
    family.server.go_on()
    has("arena", ["fresh"], ["2;1"])
    do("worlds restore #1 as hall", "hall is back")
    has("hall", ["yard"], ["1;1"])
    has("arena", ["fresh"], ["2;1"])
    do("worlds delete arena", "arena is deleted")
    do("worlds restore arena", "arena is back")
    has("arena", ["fresh"], ["2;1"])
    do("execute in minecraft:arena run forceload add 0 0 90 30", "force loaded|marked|No chunks")
    family.builder.call("the history of a restored world", "undo", lambda told: told["changed"] == 25, world="arena")
    # An agent deletes one: the same has to be true.
    well, asked = family.agent.call("worlds_delete", world="twin")
    family.check("an agent asks to delete", well and "job" in asked, asked)
    family.expect("the yes", f"soulmcp yes {asked.get('job')}", "may go on")
    told = family.agent.call("jobs_wait", job=asked.get("job", 0))
    number = told[1].get("result", {}).get("undo")
    family.check("it is gone", told[1].get("state") == "done" and number, told)
    well, told = family.agent.call("undo_run", number=number)
    family.check("and brings it back", well, told)
    has("twin", ["yard"], ["1;1"])
    return family.over()


def histories(name):
    """The history of SoulEdit follows a world to other names, and each of its grounds has its own."""
    family = Family(name)
    family.ready()
    do, passes = family.do, family.passes
    gold, none = "if block 75 -60 5 gold_block", "unless block 75 -60 5 gold_block"

    def loaded(world):
        # It opens some ticks after a start.
        family.expect(f"{world} is open", f"execute in minecraft:{world} run forceload add 64 0 90 30", "force loaded|[Mm]arked|No chunks")

    def edit(line, world, block, pattern="125 blocks"):
        """What the console types, and what is in the world then."""
        do(line, pattern)
        family.check(f"{line} in {world}: {block}", passes(f"in minecraft:{world} {block}"), "it is not so")

    def build(world):
        loaded(world)
        do(f"//world minecraft:{world}", world)
        do("//pos1 75,-60,5", "75")
        do("//pos2 79,-56,9", "125")
        edit("//set gold_block", world, gold)

    def restore(number, name):
        do(f"worlds restore #{number} as {name}", f"{name} is back")
        loaded(name)

    do("worlds create arena normal --world-type flat", "arena is ready")
    build("arena")
    do("worlds delete arena", "arena is deleted")
    do("worlds create arena normal --world-type flat", "arena is ready")
    loaded("arena")
    do("//undo", "made in another world")
    restore(1, "hall")
    edit("//undo", "hall", none)
    edit("//redo", "hall", gold)
    # Killed right after the world has come under a third name.
    do("worlds delete hall", "hall is deleted")
    restore(2, "cellar")
    family.server.process.kill()
    family.server.process.wait()
    # Its last lines are read, or they would count for the next one.
    until(5, lambda: family.server.ended is family.server.process)
    family.server.go_on()
    loaded("cellar")
    edit("//undo", "cellar", none)
    edit("//redo", "cellar", gold)
    # Under its first name, in the place of the one made there since.
    do("worlds delete arena", "arena is deleted")
    do("worlds delete cellar", "cellar is deleted")
    restore(4, "arena")
    edit("//undo", "arena", none)
    edit("//redo", "arena", gold)
    # Two grounds of one world: 5 is the first, 6 the second.
    do("worlds regen arena", "arena is new")
    loaded("arena")
    do("//undo", "made in another world")
    build("arena")
    do("worlds delete arena", "arena is deleted")
    restore(6, "hall")
    edit("//undo", "hall", none)
    edit("//redo", "hall", gold)
    do("worlds delete hall", "hall is deleted")
    restore(5, "cellar")
    do("//undo", "made in another world")
    ann = family.join("Ann")
    do("op Ann", "Ann")
    do("execute in minecraft:cellar run tp Ann 77 -50 7", "Teleported")
    # Told at once; she is there when the chunks around are loaded.
    family.becomes("Ann is in cellar", lambda: passes("in minecraft:cellar if entity @a[name=Ann,distance=0..]"))
    family.reads(ann, "//frb * 20 1h", "125")
    family.check("//frb in cellar", passes(f"in minecraft:cellar {none}"), "the gold is there")
    ann.leave()
    return family.over()


def flies(name):
    """In a world with flight, a region without it and a plot without it."""
    family = Family(name)
    family.ready()
    family.do("worlds create arena normal --world-type flat", "arena is ready")
    family.do("worlds modify arena set allow-flight true", "is now true")
    family.do("worlds modify arena set gamemode survival", "is now")
    family.do("rg define -w arena -b 60,-64,0,69,99,9 yard", "yard is a region now")
    family.do("rg flag -w arena yard fly deny", "is now|fly")
    family.do(f"plot arena:yard;1;1 setowner {NOBODY}", "owner|belongs")
    family.do("plot arena:yard;1;1 flag set fly disabled", "fly")
    family.do("execute in minecraft:arena run forceload add 0 0 90 30", "force loaded|marked")
    ben = family.join("Ben")

    def may(line, wanted):
        start = family.server.say("data get entity Ben abilities.mayfly")
        return wanted in family.server.wait_for("following entity data", 15, start)

    def at(x, wanted, what, world="arena"):
        family.server.say(f"execute in minecraft:{world} run tp Ben {x} -60 5")
        family.becomes(f"{what}: {wanted}", lambda: may("", "1b" if wanted else "0b"))
        time.sleep(0.8)
        family.check(f"{what}: it stays so", may("", "1b" if wanted else "0b"), "another plugin has changed it")

    at(75, True, "in the world")
    at(65, False, "in the region")
    at(75, True, "out of it")
    at(10, False, "in the plot")
    at(75, True, "out of that")
    at(65, False, "in the region again")
    at(10, False, "from there into the plot")
    at(75, True, "out of both")
    at(65, False, "in the region, before the world changes")
    family.do("worlds modify arena set allow-flight false", "is now false")
    at(75, False, "the world says no meanwhile")
    family.do("worlds modify arena set allow-flight true", "is now true")
    at(75, True, "and yes again")
    ben.leave()
    return family.over()


def pages(name):
    """A change on the pages of each plugin, by an agent, and what the plugin itself says."""
    family = Family(name)
    family.ready()
    agent, check = family.agent, family.check
    family.becomes("all have pages", lambda: all(one in str(agent.call("pages_list")[1]) for one in OTHERS[:4]))
    told = agent.call("pages_list")[1]
    for plugin, path in {"souledit": "max-radius", "soulguard": "prefix", "soulplots": "prefix", "soulworlds": "prefix"}.items():
        about = agent.call("pages_about", plugin=plugin, page="settings", search=path.replace("max-", ""))[1]
        full = next((one["path"] for one in about.get("values", []) if one["path"].endswith(path)), None)
        check(f"{plugin} explains {path}", full, about)
        if not full:
            continue
        read = lambda: agent.call("pages_read", plugin=plugin, page="settings", paths=[full])[1]["items"][0]["values"][full]  # noqa: B023, E731
        before = read()
        wanted = 7 if path == "max-radius" else f"{before}X"
        change = {"page": "settings", "set": {full: {"from": before, "to": wanted}}}
        well, told = agent.call("pages_change", plugin=plugin, changes=[change])
        check(f"{plugin}: {full} is changed", well and told["saved"] and read() == wanted, told)
        well, told = agent.call("undo_run", number=told.get("undo", 0))
        check(f"{plugin}: and back", well and read() == before, told)
    return family.over()


def killed(name):
    """Killed while SoulEdit builds, SoulPlots clears and SoulWorlds copies: what was said to be saved is there."""
    family = Family(name)
    family.ready()
    do, server = family.do, family.server
    do("worlds create arena normal --world-type flat", "arena is ready")
    for number, wait in enumerate((0.0, 0.05, 0.3)):
        do(f"rg define -w arena -b {60 + number},-64,0,69,99,9 r{number}", f"r{number} is a region now")
        do(f"plot arena:yard;{number + 1};1 setowner {NOBODY}", "owner|belongs")
        well, told = family.agent.call("pages_read", plugin="soulworlds", page="settings", paths=["messages.prefix"])
        change = {"page": "settings", "set": {"messages.prefix": {"from": told["items"][0]["values"]["messages.prefix"], "to": f"W{number}"}}}
        well, told = family.agent.call("pages_change", plugin="soulworlds", changes=[change])
        family.check("a setting is saved", well and told["saved"], told)
        # Saved is what a plugin has had the time to write: none of them says so for a command.
        time.sleep(2)
        running(server, family.agent)
        server.say(f"plot arena:yard;{number + 1};1 clear")
        server.say(f"worlds clone arena copy{number}")
        time.sleep(wait)
        server.process.kill()
        server.process.wait(20)
        server.go_on()
        time.sleep(2)
        # Reading the list goes on beside the tick, and longer than a moment on a busy machine.
        has_regions = lambda: all(f"r{one}" in server.ask_all("rg list -w arena") for one in range(number + 1))
        family.becomes("the regions are there", has_regions)
        owned = family.owners("arena")
        family.check("the plots are there", owned == [f"{one + 1};1" for one in range(number + 1)], owned)
        well, told = family.agent.call("pages_read", plugin="soulworlds", page="settings", paths=["messages.prefix"])
        family.check("the setting is there", well and f"W{number}" in str(told["items"]), told)
        said = server.ask_all("worlds list")
        family.check("no half of a copy", f"copy{number}" not in said or "not loaded" not in said, said)
    return family.over()


def reloads(name):
    """Each plugin is loaded again while the others are used."""
    family = Family(name)
    family.server.stop()
    settings = family.server.folder / "soulshale.toml"
    settings.write_text(settings.read_text().replace("#development = false", "development = true", 1))
    family.server.go_on()
    family.ready()
    ben = family.join("Ben")
    family.expect("an operator", "op Ben", "operator")
    line = {"world": "world", "name": "line", "steps": [box(up(0, 5), up(79, 5), "glass")]}
    for plugin in (*OTHERS, "soulmcp", *OTHERS[:2]):
        family.do(f"soulshale plugin reload {plugin}", f"(?i:{plugin}.*(reloaded|loaded again|enabled)|reloaded.*{plugin}|fail|error)")
        family.becomes(f"{plugin} is back", lambda: family.server.is_open(), 20)
        time.sleep(1)
        family.becomes("all have pages", lambda: all(one in str(family.agent.call("pages_list")[1]) for one in OTHERS[:4]))
        told = family.builder.call(f"after {plugin}: still protected", "build", lambda told: told["left-out"] == 50, **line)
        family.builder.call("undone", "undo", lambda told: told["changed"] == 30, world="world")
        family.expect("SoulPanel knows them", "soulpanel status", "souledit.*soulguard.*soulplots.*soulworlds")
        family.reads(ben, "/worlds who world", "Ben")
    ben.leave()
    return family.over()


def costs(name):
    """What all of them cost while nobody is there, against a server without plugins at the same time."""
    family, bare = Family(name), Place()
    family.ready()
    bare.start(f"together-{name}-bare", {"plugins": []})
    pair = {"without plugins": bare, "with all": family.server}
    time.sleep(15)

    def used(server):
        return sum(map(int, pathlib.Path(f"/proc/{server.process.pid}/stat").read_text().rsplit(") ", 1)[1].split()[11:13]))

    before = {what: used(server) for what, server in pair.items()}
    time.sleep(20)
    print(f"load of the machine: {os.getloadavg()[0]:.0f} on {os.cpu_count()} threads")
    for what, server in pair.items():
        cpu = (used(server) - before[what]) / os.sysconf("SC_CLK_TCK") / 20 * 100
        memory = re.search(r"VmRSS:\s+(\d+)", pathlib.Path(f"/proc/{server.process.pid}/status").read_text())[1]
        ticks = [line.split("INFO]: ")[-1] for line in server.ask_all("tick query").splitlines()]
        print(f"{what}: {cpu:.2f} % of a processor, {int(memory) // 1024} MiB, {ticks}")
    bare.stop()
    return family.over()


def ask_all(server, line, seconds=0.6):
    """All that is said within a moment."""
    start = server.say(line)
    time.sleep(seconds)
    return "\n".join(server.lines[start:])


Place.ask_all = ask_all
TRIALS = {one.__name__: one for one in (edits, worlds, histories, flies, pages, killed, reloads, starts, costs)}


def one(name):
    with TURNS:
        began = time.monotonic()
        server = TRIALS[name](name)
        print(f"{name} took {time.monotonic() - began:.0f} s", flush=True)
        return server


if __name__ == "__main__":
    names = sys.argv[1:] or list(TRIALS)
    if not set(names) <= set(TRIALS):
        sys.exit(__doc__)
    packages()
    build(".", "native")
    tester.build()
    trials(one, names)
