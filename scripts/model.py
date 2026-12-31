#!/usr/bin/env python3
"""A real AI model at a real server: a place to try by hand whether agents understand what they are told.

usage: model.py serve <folder>                     starts the server and players, until `stop` is typed into
                                                   the file `do` of the folder
       model.py <folder> <key> start               what the server says of itself, its functions and tasks
       model.py <folder> <key> about <function>    what a function takes
       model.py <folder> <key> call <function> '<input as JSON>'
       model.py <folder> <key> task <name> '<blanks as JSON>'    a ready-made task

`serve` needs SOULEDIT, SOULGUARD and SOULPLOTS, and RIGHTS as in building.py. It makes the keys anna, carl,
dora (each trusted by the player of this name), area and eve. A model gets one key, the last four lines above
and a task. The folder then has:
- `do`: lines such as `say list` for the console or `anna //undo` for a player are done once
- `heard`: what players and the console were told

Carl's questions are answered with yes after ten seconds, and dora takes her trust back as soon as a build of
hers is seen to run. By starting the server you accept Minecraft's EULA (https://aka.ms/MinecraftEULA).
"""

import hashlib
import json
import os
import pathlib
import re
import sys
import threading
import time
import uuid

import tester
from agents import NEW, Agent, Place, until
from building import FREE, HUGE
from project import TARGET

REGIONS = """regions:
  home: {type: cuboid, min: {x: 200, y: -64, z: 200}, max: {x: 219, y: 99, z: 219}, owners: {players: [anna]}}
  bakery: {type: cuboid, min: {x: 224, y: -64, z: 200}, max: {x: 239, y: 99, z: 219}, owners: {players: [ben]}}
"""


def offline(name):
    """The UUID of a player on a server without accounts."""
    digest = bytearray(hashlib.md5(f"OfflinePlayer:{name}".encode()).digest())
    digest[6], digest[8] = digest[6] & 0x0F | 0x30, digest[8] & 0x3F | 0x80
    return str(uuid.UUID(bytes=bytes(digest)))


def serve(folder):
    folder.mkdir(parents=True, exist_ok=True)
    own = TARGET / "server/model-files"
    lot = lambda owner: {"owner": owner, "joins": ""}  # noqa: E731
    plots = {"plots;3;3": {"lots": {"3;3": lot(offline("carl"))}}, "plots;3;4": {"lots": {"3;4": lot(offline("ben"))}}}
    texts = {
        "soulshale.toml": '[extra-worlds.plots]\ngenerator = "flat"\n',
        "plugins/souledit/config.toml": HUGE,
        "plugins/soulguard/worlds/world/regions.yml": REGIONS,
        "plugins/soulplots/worlds.toml": '[worlds.plots]\nplot = { size = 20, height = -61 }\nroad.height = -61\nwall.height = -61\nworld.gamemode = "none"\n',
        "plugins/soulplots/plots.log": json.dumps({"plots": plots}),
    }
    files = {"plugins": [pathlib.Path(os.environ[word]).resolve() for word in ("SOULEDIT", "SOULGUARD", "SOULPLOTS", "RIGHTS")]}
    for path, text in texts.items():
        (own / path).parent.mkdir(parents=True, exist_ok=True)
        (own / path).write_text(text)
        files.setdefault(str(pathlib.PurePath(path).parent), []).append(own / path)
    server = Place()
    server.begin("model", files, f"[limits]\ncalls-a-minute = 1000\n{FREE}")
    server.expect("SoulPlots offers functions", "soulmcp functions soulplots", r"soulplots\.change . change")
    agents = {name: server.agent(name, "build") for name in ("anna", "carl", "dora", "area")}
    agents["eve"] = server.agent("eve", "moderate")
    server.expect("plots", "soulmcp key allow carl soulplots.*", "carl may use")
    server.expect("an area", "soulmcp key area area world 100,-64,100 119,100,119", "only within")
    (folder / "keys.json").write_text(json.dumps({name: [one.port, one.key] for name, one in agents.items()}))
    players = {name: tester.Player(tester.build(), server, name) for name in ("anna", "carl", "dora")}

    def trust(name):
        player = players[name]
        until(30, lambda: player.hears("health"))
        server.say(f"op {name}")
        time.sleep(1)
        start = len(player.heard)
        player.send(f"/soulmcp trust {name}")
        player.send((player.hears("chat", "To agree, type", start) or "").split("type ")[-1].strip())
        server.check(f"{name} trusts", player.hears("chat", "on your behalf now", start), player.heard[start:])

    for name in players:
        trust(name)
    (folder / "do").write_text("")
    print("ready", flush=True)
    seen, looked, done = 0, 0, set()
    end = time.monotonic() + 3600
    while time.monotonic() < end:
        lines = (folder / "do").read_text().splitlines()
        for line in lines[seen:]:
            if line == "stop":
                server.stop()
                return
            name, _, rest = line.partition(" ")
            if name == "say":
                server.say(rest)
            elif name == "join":
                players[rest] = tester.Player(tester.build(), server, rest)
            else:
                players[name].send(rest)
        seen = len(lines)
        for line in server.lines[looked:]:
            if asked := re.search(r"agent carl waits for you", line):
                number = waiting(server)
                threading.Timer(10, server.say, [f"soulmcp yes {number}"]).start()
                print("asked", asked[0], number, flush=True)
        looked = len(server.lines)
        if "dora" not in done and builds_now(server, "dora"):
            done.add("dora")
            players["dora"].send("/soulmcp trust dora no")
            print("dora takes it back", flush=True)
        said = [f"{name}: {line}" for name, player in players.items() for line in player.heard if line.startswith(("chat", "title"))]
        (folder / "heard").write_text("\n".join(said + ["CONSOLE"] + server.lines[-2000:]))
        time.sleep(0.3)


def waiting(server):
    """The number of the newest question to a person."""
    until(3, lambda: any(re.search(r"yes, \d+ ", line) for line in server.lines[-20:]))
    return next((found[1] for line in reversed(server.lines) if (found := re.search(r"yes, (\d+) ", line))), "")


def builds_now(server, key):
    """Whether a build of this key runs as a job."""
    log = "".join(file.read_text() for file in (server.folder / "plugins/soulmcp/log").glob("*.jsonl"))
    lines = [line for line in log.splitlines() if '"souledit.build"' in line and '"what":"begins"' in line]
    return any(f'"key":"{key}"' in line and '"preview":true' not in line for line in lines)


def ask(folder, name, what, *rest):
    port, key = json.loads((folder / "keys.json").read_text())[name]
    agent = Agent(port, key, NEW)

    def all_of(kind):
        found, cursor = [], {}
        while True:
            answer = agent.ask(f"{kind}/list", cursor)[1]["result"]
            found += answer[kind]
            if "nextCursor" not in answer:
                return found
            cursor = {"cursor": answer["nextCursor"]}

    match what:
        case "start":
            print(agent.ask("server/discover")[1]["result"].get("instructions", ""), "\n\nFUNCTIONS")
            for one in all_of("tools"):
                print("-", one["name"], list(one["inputSchema"].get("properties", {})), ":", one["description"])
            print("\nTASKS")
            for one in all_of("prompts"):
                print("-", one["name"], [blank["name"] for blank in one.get("arguments", [])], ":", one["description"])
        case "about":
            print(json.dumps([one for one in all_of("tools") if one["name"] == rest[0]], ensure_ascii=False, indent=1))
        case "task":
            given = {"name": rest[0], "arguments": json.loads(rest[1]) if len(rest) > 1 else {}}
            print(json.dumps(agent.ask("prompts/get", given)[1], ensure_ascii=False, indent=1))
        case "call":
            well, told = agent.call(rest[0], **(json.loads(rest[1]) if len(rest) > 1 else {}))
            print("" if well else "ERROR", told if isinstance(told, str) else json.dumps(told, ensure_ascii=False))


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "serve":
        serve(pathlib.Path(sys.argv[2]).resolve())
    elif len(sys.argv) > 3:
        ask(pathlib.Path(sys.argv[1]).resolve(), *sys.argv[2:])
    else:
        sys.exit(__doc__)
