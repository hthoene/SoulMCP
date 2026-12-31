#!/usr/bin/env python3
"""Data packs an agent writes and switches, functions plugins offer each other, and jobs as tasks of MCP, on
a real server: what each key may do, what a broken or hostile pack comes to, and what is left of one if the
server is killed meanwhile.

usage: packs.py [trial]...

Without a word all of them, side by side: writes, worlds, hostile, killed, plain, tasks.

Builds the packages first; SKIP_BUILD=1 uses those in dist/. By starting the server you accept Minecraft's
EULA (https://aka.ms/MinecraftEULA).
"""

import os
import re
import sys
import time
from concurrent.futures import ThreadPoolExecutor

from agents import Place, until
from orders import MORE
from project import ROOT
from server import build, trials

META = '{"pack": {"description": "Ours", "min_format": 129, "max_format": 129}}'
LOAD = "data/minecraft/tags/function/load.json"
FREE = "[commands]\nfree = true\n"
WAITS = "waiting for a person"
# A dimension with a type and a biome of its own.
MALL, LOW, AISLE = "data/shop/dimension/mall.json", "data/shop/dimension_type/low.json", "data/shop/worldgen/biome/aisle.json"
LAND = """{"type": "shop:low", "generator": {"type": "minecraft:flat", "settings": {"biome": "shop:aisle", "features": false,
    "lakes": false, "layers": [{"block": "minecraft:stone", "height": 3}], "structure_overrides": []}}}"""
TASKS = "io.modelcontextprotocol/tasks"


def files(given):
    return [{"path": path} | ({} if text is None else {"text": text}) for path, text in given.items()]


def begun(name, settings=""):
    """A server, a key with all rights, and a call to which a person says yes."""
    server = Place()
    server.begin(name, {"plugins": [ROOT / "dist/slow.soul"]}, settings=MORE + settings)
    chief = server.agent("chief", "full")

    def agreed(function, agent=chief, /, **given):
        """Whether it was done, the answer or why not, and what a person was asked."""
        start = len(server.lines)
        well, told = agent.call(function, **given)
        if not (well and told.get("state") == WAITS):
            return False, told, None
        # The last line of a question, with the answers to click.
        until(5, lambda: any("· details" in one for one in server.lines[start:]))
        question = " ".join(server.lines[start:])
        server.say(f"soulmcp yes {told['job']}")
        told = agent.call("jobs_wait", job=told["job"], seconds=50)[1]
        return told["state"] == "done", told.get("result") or told.get("why"), question

    return server, chief, agreed


def write(agreed, given, pack="shop", **others):
    return agreed("datapacks_write", pack=pack, files=files(given), **others)


def end(server, *known):
    server.stop()
    bad = [one for one in server.lines if re.search("panicked|leaked| ERROR", one) and not re.search("|".join(known) or "^$", one)]
    server.check("a clean log", not bad, bad[:5])
    return server


def writes(name):
    """A pack from the first file to its end."""
    server, chief, agreed = begun(name, FREE)
    check, folder = server.check, server.folder / "world/datapacks/shop"
    look = server.agent("look", "operate")
    for function in ("datapacks_write", "datapacks_switch"):
        well, told = look.call(function, pack="shop", files=[], on=True)
        check(f"operate has no {function}", not well and function in str(told), told)

    first = {"pack.mcmeta": META, "data/shop/function/open.mcfunction": "say the shop is open\n",
             LOAD: '{"values": ["shop:open"]}'}  # fmt: skip
    well, told = chief.call("datapacks_write", pack="shop", files=files(first), preview=True)
    check("a preview", well and told["is-new"] and not folder.exists(), told)
    well, told, question = write(agreed, first)
    check("a new one", well and told["on"] and told["is-new"], told)
    for part in ("shop", "at each start and reload", "run as the server", "loaded anew", "say the shop is open"):
        check(f"the question has {part!r}", part in str(question), question)
    check("it runs by itself", until(5, lambda: any("the shop is open" in one for one in server.lines)), server.lines[-5:])
    server.expect("it is on", "datapack list enabled", "file/shop")
    new = told["undo"]
    given = {"data/shop/advancement/a.json": '{"criteria": {"a": {"trigger": "minecraft:tick"}}, "rewards": {"function": "shop:open"}}',
             "data/minecraft/tags/block/ours.json": '{"replace": true, "values": []}', "data/shop/function/open.mcfunction": "say open\n"}  # fmt: skip
    told = chief.call("datapacks_write", pack="shop", files=files(given))[1]
    for part in ("a.json runs a function by itself", "ours.json replaces what", "load.json, which is there already"):
        check(f"a change says {part!r}", part in told["what"], told)
    server.say(f"soulmcp no {told['job']}")
    told = chief.call("datapacks_write", pack="twin", files=files({"pack.mcmeta": META, "data/shop/function/open.mcfunction": "say twin"}))[1]
    check("a file that another pack has", "The data pack shop has data/shop/function/open.mcfunction, too" in told["what"], told)
    server.say(f"soulmcp no {told['job']}")

    second = {"data/shop/function/open.mcfunction": "say the second one\nfunction shop:more\n",
              "data/shop/function/more.mcfunction": "execute as @a run say more\n",
              "data/shop/loot_table/box.json": '{"pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "minecraft:stone"}]}]}'}  # fmt: skip
    well, told, _ = write(agreed, second)
    check("a changed one", well and "changed data/shop/function/open.mcfunction" in told["files"], told)
    changed = told["undo"]
    server.expect("it counts", "function shop:open", "the second one")
    server.expect("the loot table counts", "loot give @a loot shop:box", "(?i)no player|dropped|gave")

    # Each of these the server cannot read, and all is as before.
    broken = {
        "a function": {"data/shop/function/open.mcfunction": "say fine\ngive\n"},
        "a loot table": {"data/shop/loot_table/box.json": '{"pools": [{"rolls": "many"}]}'},
        "a recipe": {"data/shop/recipe/a.json": '{"type": "minecraft:crafting_shaped"}'},
        "an advancement": {"data/shop/advancement/a.json": '{"criteria": 5}'},
        "a tag": {"data/shop/tags/item/all.json": '{"values": ["minecraft:nothing_like_it"]}'},
        "a tag of functions": {LOAD: '{"values": ["shop:nowhere"]}'},
    }
    before = {path.relative_to(folder): path.read_bytes() for path in folder.rglob("*") if path.is_file()}
    for what, given in broken.items():
        well, told, _ = write(agreed, given)
        name = next(iter(given))
        check(f"{what} that is broken", not well and "Nothing has happened" in str(told) and f"file/shop {name}" in str(told), told)
        now = {path.relative_to(folder): path.read_bytes() for path in folder.rglob("*") if path.is_file()}
        check(f"{what}: the files are as before", now == before, sorted(map(str, now)))
    server.expect("the old one counts", "function shop:open", "the second one")
    well, told = chief.call("datapacks_write", pack="shop", files=files(broken["a recipe"]), preview=True)
    check("a preview finds it, too", not well and "data/shop/recipe/a.json" in str(told), told)
    well, told, _ = write(agreed, {"pack.mcmeta": META, "data/bad/recipe/a.json": "{}"}, pack="bad")
    check("a new one that is broken", not well and not folder.with_name("bad").exists(), told)

    # A person reads each one.
    well, told = chief.call("datapacks_write", pack="shop", files=files({"data/shop/function/x.mcfunction": "say x"}))
    server.expect("no yes for a while", f"soulmcp yes {told['job']} always", "each call does something else")
    server.say(f"soulmcp no {told['job']}")

    well, told, _ = agreed("undo_run", number=changed)
    check("taken back", well, told)
    server.expect("the first one counts", "function shop:open", "the shop is open")
    check("without the new file", not (folder / "data/shop/function/more.mcfunction").exists(), "it is there")
    well, told, _ = agreed("undo_run", number=told["undo"]) if well else (False, told, None)
    check("and once more", well, told)
    server.expect("the second one again", "function shop:open", "the second one")

    well, told, question = agreed("datapacks_switch", pack="file/shop", on=False)
    check("off", well and not told["on"], (told, question))
    server.expect("its function is gone", "function shop:open", "(?i)unknown")
    well, told, _ = write(agreed, {"data/shop/function/open.mcfunction": "say while it is off\n"})
    check("written while it is off", well and not told["on"], told)
    server.expect("it stays off", "datapack list available", "file/shop")
    well, told, _ = agreed("datapacks_switch", pack="shop", on=True)
    check("on", well and told["on"], told)
    server.expect("now it counts", "function shop:open", "while it is off")
    well, told, _ = write(agreed, {"pack.mcmeta": META, "data/last/function/a.mcfunction": "say last\n"}, pack="last")
    check("another one", well and told["on"], told)
    well, told, _ = agreed("datapacks_switch", pack="shop", on=False)
    before = told["undo"] if well else 0
    check("off before another one", well, told)
    well, told, _ = agreed("undo_run", number=before)
    names = [one["name"] for one in chief.call("datapacks_list")[1]["packs"] if one["on"]]
    check("back at its place in the order", well and names.index("file/shop") < names.index("file/last"), (told, names))
    well, told, _ = write(agreed, {"pack.mcmeta": META, "data/end/function/a.mcfunction": "say end\n"}, pack="end")
    order = lambda: [one["name"] for one in chief.call("datapacks_list")[1]["packs"] if one["on"]]  # noqa: E731
    check("three in their order", well and order()[-3:] == ["file/shop", "file/last", "file/end"], (told, order()))
    well, told, _ = agreed("datapacks_switch", pack="last", on=False)
    middle = told["undo"] if well else 0
    server.expect("the one behind it goes, too", 'datapack disable "file/end"', "(?i)disabl")
    until(10, lambda: "file/end" not in order())
    well, told, question = agreed("undo_run", number=middle)
    check("the one before it tells the place, too", well and order()[-2:] == ["file/shop", "file/last"] and "right after the data pack shop" in str(question), (told, question, order()))
    well, told, _ = agreed("datapacks_switch", pack="last", on=False)
    middle = told["undo"] if well else 0
    well, told, _ = agreed("datapacks_switch", pack="shop", on=False)
    first = told["undo"] if well else 0
    well, told, _ = agreed("undo_run", number=middle)
    check("no place left: it says so and does nothing", not well and "place in the order is gone" in str(told) and "file/last" not in order(), (told, order()))
    check("the other one comes back", agreed("undo_run", number=first)[0] and order()[-1] == "file/shop", order())
    well, told, _ = agreed("datapacks_switch", pack="last", on=True, after="file/shop")
    check("on at a place", well and order()[-2:] == ["file/shop", "file/last"], (told, order()))
    # What somebody else has broken is told, and no reason to refuse.
    other = folder.with_name("last") / "data/last/function/b.mcfunction"
    other.write_text("give\n")
    well, told, _ = write(agreed, {"data/shop/function/x.mcfunction": "say x\n"})
    check("what is left out of another pack", well and "file/last data/last/function/b.mcfunction" in str(told["left-out"]), told)
    # What a person has put there is not switched on by an agent if it could not have written it.
    evil = folder.with_name("evil")
    (evil / "data/evil/function").mkdir(parents=True)
    (evil / "pack.mcmeta").write_text(META)
    (evil / "data/evil/function/a.mcfunction").write_text("op Eve\n")
    server.expect("a person has it off", 'datapack disable "file/evil"', "(?i)disabl|not enabled|unknown")
    well, told, _ = agreed("datapacks_switch", pack="evil", on=True)
    check("no pack with op", not well and "op" in str(told), told)

    well, told, _ = agreed("undo_run", number=new)
    check("the whole pack goes", well and not folder.exists(), told)
    return end(server, "Failed to load function", "Registry loading errors", "Couldn't (load|read)", "tag", "shop", "bad:", "Broken")


def worlds(name):
    """What is only read at a start: checked before, there after a restart, and gone again."""
    server, chief, agreed = begun(name, FREE)
    check, folder = server.check, server.folder / "world/datapacks/shop"
    vanilla = next((server.folder / "cache/vanilla").glob("*/data/minecraft"))
    good = {"pack.mcmeta": META, MALL: LAND, LOW: (vanilla / "dimension_type/overworld.json").read_text(),
            AISLE: (vanilla / "worldgen/biome/plains.json").read_text()}  # fmt: skip
    broken = {
        "a biome": ({AISLE: '{"temperature": "warm"}'}, f"file/shop {AISLE}"),
        "no JSON": ({AISLE: "{"}, "no JSON"),
        "a dimension": ({MALL: LAND.replace("shop:aisle", "shop:nowhere")}, f"file/shop {MALL}"),
        "a type that is not there": ({MALL: LAND.replace("shop:low", "shop:high")}, "shop:mall"),
        "a tag": ({"data/minecraft/tags/worldgen/biome/is_overworld.json": '{"values": ["shop:aisle"]}'}, "required"),
    }
    for what, (given, why) in broken.items():
        well, told, _ = write(agreed, good | given)
        check(f"{what} that is broken", not well and "Nothing has happened" in str(told) and why in str(told) and not folder.exists(), told)
    check("only the first mistake of a dimension", "first mistake" in str(write(agreed, good | broken["a dimension"][0])[1]), "it does not say so")

    # One check at a time: the others are told to try again.
    given = {"pack": "shop", "files": files(good), "preview": True}
    with ThreadPoolExecutor(4) as pool:
        told = [one.result() for one in [pool.submit(chief.call, "datapacks_write", **given) for _ in range(4)]]
    busy = [told for well, told in told if not well]
    check("several at once", 0 < len(busy) < 4 and all("busy" in str(one) and "Try again" in str(one) for one in busy), told)

    given = good | {"data/minecraft/tags/worldgen/biome/is_overworld.json": '{"values": [{"id": "shop:aisle", "required": false}]}'}
    well, told, question = write(agreed, given)
    check("a good one", well and told["is-new"] and told["on"], told)
    check("the answer says from when on", well and "next start" in str(told.get("from-next-start")), told)
    check("so does the question", "next start" in str(question), question)
    made = told["undo"] if well else 0
    server.expect("it is not there yet", "execute in shop:mall run seed", "(?i)unknown dimension|unknown")
    server.stop()
    server.go_on()
    server.expect("it is there after a restart", "execute in shop:mall run seed", "Seed")
    server.expect("with its biome", "execute in shop:mall positioned 0 0 0 run locate biome shop:aisle", "(?i)aisle")
    well, told, _ = write(agreed, {AISLE: '{"temperature": "warm"}'})
    check("a mistake in one that is on", not well and str(told).count(f"file/shop {AISLE}") == 1 and "minecraft:dimension" not in str(told), told)
    well, told, _ = write(agreed, {AISLE: None})
    check("a biome that is needed does not go", not well and "Nothing has happened" in str(told), told)
    well, told, question = agreed("datapacks_switch", pack="shop", on=False)
    check("off", well and "next start" in str(told.get("from-next-start")) and "next start" in str(question), (told, question))
    well, told, _ = agreed("datapacks_switch", pack="shop", on=True)
    check("on", well and "next start" in str(told.get("from-next-start")), told)
    well, told, question = agreed("undo_run", number=made)
    check("the whole pack goes", well and not folder.exists() and "next start" in str(told.get("note")) and "next start" in str(question), (told, question))
    server.stop()
    server.go_on()
    server.expect("so does the dimension", "execute in shop:mall run seed", "(?i)unknown")
    return end(server, "shop:mall")


def hostile(name):
    """What a pack must not become a way to."""
    server, chief, agreed = begun(name, FREE)
    check, packs = server.check, server.folder / "world/datapacks"
    begin = {"pack.mcmeta": META, "data/shop/function/a.mcfunction": "say a\n"}
    well, told, _ = write(agreed, begin)
    check("a pack", well, told)

    def refused(what, given, why="", pack="shop"):
        well, told = chief.call("datapacks_write", pack=pack, files=files(given) if isinstance(given, dict) else given)
        check(f"refused: {what}", not well and why in str(told), str(told)[:400])

    function = "data/shop/function/b.mcfunction"
    for path in ("../../../ops.json", "data/shop/function/../../../../../../ops.json", "/etc/passwd", "data\\shop\\a",
                 "data/shop/function/..", "data/shop/dimension/a.nbt", "data/shop/worldgen/a.json",
                 "data/shop/structure/a.nbt", "evil/data/shop/function/a.mcfunction"):  # fmt: skip
        refused(path, {path: "{}"}, "cannot be there" if path.startswith(("evil", "data/shop/d", "data/shop/w", "data/shop/s")) else "is no path")
    for pack in ("..", "../shop", "a/b", "", ".hidden", "file/../x", "vanilla\u202e", "new, checked by SoulMCP"):
        refused(f"the pack {pack!r}", begin, pack=pack)
    for line in ("op Eve", "minecraft:op Eve", "stop", "execute as @a run op Eve", "soulmcp yes 1", "talk hi", "reload",
                 "datapack disable vanilla", "execute as @a[name=\"x run say\"] run stop", "whitelist off", "/say hi",
                 "summon command_block_minecart ~ ~ ~ {Command:\"op Eve\"}", "$$(line)", "say a\nstop",
                 "$scoreboard objectives modify a displayname $(a)$(b)", "debug function shop:a"):  # fmt: skip
        refused(line, {function: line})
    refused("a click", {"data/shop/loot_table/a.json": '{"x": {"click_event": {"action": "run_command"}}}'}, "command")
    refused("a click in a dialog", {"data/shop/dialog/a.json": '{"action": {"type": "run_command"}}'}, "command")
    refused("a filter", {"pack.mcmeta": '{"pack": {"description": "x"}, "filter": {"block": [{"path": ".*"}]}}'}, "filter")
    given = {"name": "datapacks_write", "arguments": {"pack": "shop", "files": files({function: "#" * (5 << 20)})}}
    try:
        status = chief.ask("tools/call", given)[0]
    except OSError:
        status = "closed"
    check("refused: a huge file", status in (413, "closed"), status)
    refused("many files", {f"data/shop/function/{n}.mcfunction": "" for n in range(101)}, "100")
    refused("twice", files({function: "say a"}) * 2, "twice")
    refused("no description", {"pack.mcmeta": None})

    # Not past it with the other functions.
    for path in ("world/datapacks/shop/data/shop/function/c.mcfunction", "world/datapacks/new/pack.mcmeta", "x/DataPacks/a"):
        well, told = chief.call("files_write", path=path, text="op Eve")
        check(f"files.write to {path}", not well and "datapacks.write" in str(told), told)
    (server.folder / "stuff").mkdir()
    well, told = chief.call("files_move", **{"from": "stuff", "to": "world/datapacks/stuff"})
    check("files.move", not well and "datapacks.write" in str(told), told)
    # Links a person or another program has made.
    os.symlink("/etc", packs / "shop/data/shop/function/etc")
    refused("a link in the pack", {function: "say b"}, "link")
    (packs / "shop/data/shop/function/etc").unlink()
    os.symlink(server.folder / "plugins", packs / "linked")
    refused("a pack that is a link", begin, "link", pack="linked")
    (packs / "linked").unlink()

    # Less than all.
    server.say("soulmcp key deny chief soulmcp.command.kill")
    time.sleep(0.3)
    refused("what the key may not run", {function: "kill @a"}, "may not run")
    server.say("soulmcp key deny chief soulmcp.command.function")
    time.sleep(0.3)
    refused("without function", {function: "say b"}, "function")
    server.say("soulmcp key allow chief soulmcp.command.function")
    server.say("soulmcp key deny chief soulmcp.world.world_nether")
    time.sleep(0.3)
    refused("without all worlds", {function: "say b"}, "worlds")
    off = begun(f"{name}-off")
    well, told = off[1].call("datapacks_write", pack="shop", files=files(begin))
    check("nothing without free commands", not well and "datapacks_write" in str(told), told)
    off[0].expect("the console says why", "soulmcp test chief datapacks.write", "commands.free = true")
    end(off[0])
    return end(server)


def killed(name):
    """The server dies before it has read a pack: the next one starts with what was there."""
    server, chief, agreed = begun(name, FREE)
    check, folder = server.check, server.folder / "world/datapacks/shop"
    trial = server.folder / "plugins/soulmcp/datapack-trial.json"
    old, function = "say old\n", folder / "data/shop/function/a.mcfunction"
    well, told, _ = write(agreed, {"pack.mcmeta": META, "data/shop/function/a.mcfunction": old})
    check("a pack", well, told)

    def dies(what, pack, given):
        well, told = chief.call("datapacks_write", pack=pack, files=files(given))
        check(f"{what}: asked", well and told.get("state") == WAITS, told)
        server.say(f"soulmcp yes {told['job']}")
        end = time.monotonic() + 20
        while not (trial.exists() and (folder.parent / pack / next(iter(given))).exists()) and time.monotonic() < end:
            pass
        server.process.kill()
        check(f"{what}: in the middle of it", trial.exists(), "it was too late")
        server.process.wait()
        server.go_on()
        check(f"{what}: the log says so", any("had just changed" in one for one in server.lines), server.lines[:40])
        check(f"{what}: it is settled", not trial.exists(), "it is still there")

    # The server's check has nothing against them, but nobody knows whether it has read them.
    land = LAND.replace("shop:low", "overworld").replace("shop:aisle", "plains")
    dies("a change", "shop", {MALL: land, "data/shop/function/a.mcfunction": "say new\n"})
    check("the old one is back", function.read_text() == old and not (folder / MALL).exists(), "it is another one")
    server.expect("and counts", "function shop:a", "old")
    server.expect("without the dimension", "execute in shop:mall run seed", "(?i)unknown")
    dies("a new one", "fresh", {"pack.mcmeta": META, "data/fresh/dimension/a.json": land})
    check("the new one is gone", not folder.with_name("fresh").exists(), "it is there")
    numbers = [one["undo"] for one in chief.call("undo_list")[1].get("entries", []) if "fresh" in str(one)]
    check("nothing to take back", not numbers, numbers)
    well, told, _ = write(agreed, {"data/shop/function/a.mcfunction": "say newer\n"})
    check("it goes on", well, told)
    return end(server)


def plain(name):
    """Functions plugins offer each other."""
    server, chief, agreed = begun(name, "[functions]\ninterfaces = true\n")
    check = server.check
    well, told = chief.call("plugins_api_list")
    names = {one["name"]: one for one in told["interfaces"]} if well else {}
    own = names.get("slow:plain")
    check("one with a restricted function", own == {"name": "slow:plain", "version": "1.2", "plugin": "slow",
          "functions": own and own["functions"], "restricted": ["guarded"]} and set(own["functions"]) == {"echo", "guarded"}, told)  # fmt: skip
    check("none with a way of its own", not [one for one in names if re.search(":(tools|panel)$|^soul(mcp|panel)", one)], names)
    low = server.agent("low", "operate")
    for function in ("plugins_api_list", "plugins_api_call"):
        well, told = low.call(function, name="slow:plain", function="echo")
        check(f"operate has no {function}", not well and function in str(told), told)

    def called(**given):
        return agreed("plugins_api_call", **{"name": "slow:plain", "function": "echo"} | given)

    well, told, question = called(input={"price": 5, "deep": [{"a": "b"}]})
    got = told["answer"]["got"] if well else {}
    check("the values", well and got.get("price") == 5 and got.get("deep") == [{"a": "b"}], told)
    check("who asks", got.get("_by", {}).get("agent") == "chief", told)
    check("no secret", "hunter2" not in str(told), told)
    for part in ("echo", "slow:plain 1.2", "the plugin slow", "price", "nothing takes it back"):
        check(f"the question has {part!r}", part in str(question), question)
    well, told, question = called(input={"password": "opensesame"})
    check("nor under its name", well and "opensesame" not in str(told), told)
    check("nor in the question and the log", question and "opensesame" not in "".join(server.lines), question)
    well, told, question = called(function="guarded")
    check("a restricted one says so", well and "it trusts" in str(question), (told, question))
    for what, given in {"slow:panel": {"name": "slow:panel", "function": "read"}, "ours": {"name": "soulmcp", "function": "x"},
                        "no function": {"function": "nothing"}, "somebody else": {"input": {"_by": {"agent": "Ann"}}},
                        "very much": {"input": {"a": "x" * 5000}}, "what nobody sees": {"input": {"a": "\u202e"}}}.items():  # fmt: skip
        well, told, question = called(**given)
        check(f"refused: {what}", not well and question is None, told)
    server.say("slow never echo")
    time.sleep(0.3)
    start = len(server.lines)
    well, told, _ = called(input={})
    check("no answer is no failure to repeat", not well and "do not call it again" in str(told), told)
    check("called once", not [one for one in server.lines[start:] if one.endswith("echo") and "WARN" in one], "it ran again")
    server.expect("no yes for a while", "soulmcp test chief plugins.api-call", "yes")
    return end(server)


def tasks(name):
    """A long call as a task of MCP."""
    server, chief, _ = begun(name, '[confirm]\ndefault = "danger"\n')
    check = server.check
    _, about = chief.ask("server/discover")
    check("it offers them", TASKS in about["result"]["capabilities"].get("extensions", {}), about)
    chief.can = {"extensions": {TASKS: {}}}
    _, message = chief.ask("tools/call", {"name": "server_lag", "arguments": {"seconds": 6}})
    task = message["result"]
    check("a task", task.get("resultType") == "task" and task["status"] == "working", message)
    ask = lambda method, agent=chief: agent.ask(method, {"taskId": task["taskId"]})[1]  # noqa: E731
    seen = until(20, lambda: (now := ask("tasks/get")["result"])["status"] != "working" and now)
    check("its end", seen and seen["status"] == "completed" and "average-ms" in str(seen["result"]), seen)
    _, message = chief.ask("tools/call", {"name": "server_lag", "arguments": {"seconds": 40}})
    task = message["result"]
    ask("tasks/cancel")
    seen = until(20, lambda: (now := ask("tasks/get")["result"])["status"] != "working" and now)
    check("cancelled", seen and seen["status"] == "cancelled", seen)
    other = server.agent("other", "full")
    other.can = chief.can
    check("not for another key", ask("tasks/get", other).get("error", {}).get("code") == -32602, "it was told")
    chief.can = {}
    check("not for a program without them", ask("tasks/get").get("error", {}).get("code") == -32021, "it was told")
    return end(server)


TRIALS = {"writes": writes, "worlds": worlds, "hostile": hostile, "killed": killed, "plain": plain, "tasks": tasks}


if __name__ == "__main__":
    build(".", "native")
    build("scripts/slow", "native")
    trials(lambda name: TRIALS[name](name), sys.argv[1:] or TRIALS)
