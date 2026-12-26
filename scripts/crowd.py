#!/usr/bin/env python3
"""Many players and many agents at once: each player trusts several keys, and all of them build for all
of these players at the same time. Everybody has only their own region, limit and undo, and ticks go on.

usage: SOULEDIT=<souledit.soul> SOULGUARD=<soulguard.soul> crowd.py

PLAYERS says how many come (50), KEYS how many agents there are (10). Builds the package of SoulMCP
first; SKIP_BUILD=1 uses the one in dist/. By starting the server you accept Minecraft's EULA
(https://aka.ms/MinecraftEULA).
"""

import os
import pathlib
import re
import time
from concurrent.futures import ThreadPoolExecutor

import tester
from agents import Place, until
from project import TARGET
from server import build, report, trials

PLAYERS, KEYS = int(os.environ.get("PLAYERS", "50")), int(os.environ.get("KEYS", "10"))
# How many keys a player trusts, and builds that each of these makes for them.
TRUSTS, BUILDS = 3, 4
GROUND = -60
# Everybody has a region 10 wide, side by side. A build covers it and half of both beside it.
WIDE, FIRST = 10, 1000
# The limit some have given themselves, which is less than a build.
LITTLE = 60


def region(name, x, owner):
    return (
        f"  {name}: {{type: cuboid, min: {{x: {x}, y: -64, z: 0}}, max: {{x: {x + WIDE - 1}, y: 99, z: 9}}, "
        f"owners: {{players: [{owner}]}}}}\n"
    )


def crowd(name):
    own = TARGET / "server" / f"{name}-files"
    own.mkdir(parents=True, exist_ok=True)
    who = [f"p{number:02}" for number in range(PLAYERS)]
    rows = [("before", "nobody_a"), *((f"of-{one}", one) for one in who), ("behind", "nobody_b")]
    text = "".join(region(called, FIRST + WIDE * (at - 1), owner) for at, (called, owner) in enumerate(rows))
    (own / "regions.yml").write_text("regions:\n" + text)
    plugins = [pathlib.Path(os.environ[word]).resolve() for word in ("SOULEDIT", "SOULGUARD")]
    files = {"plugins": plugins, "plugins/soulguard/worlds/world": [own / "regions.yml"]}
    server = Place()
    free = "".join(f"{word} = 0\n" for word in ("calls-a-minute", "requests-a-minute", "calls-at-once", "jobs-at-once"))
    server.begin(name, files, f"connections = {PLAYERS * 4}\n[limits]\n{free}")
    check, expect = server.check, server.expect
    agents = [server.agent(f"key{number}", "build") for number in range(KEYS)]
    eye = server.agent("eye", "look")
    # With room for all of them.
    properties = server.folder / "server.properties"
    properties.write_text(f"{properties.read_text()}max-players=200\n")
    server.stop()
    server.go_on()
    expect("SoulEdit offers functions", "soulmcp functions souledit", r"souledit\.build . change")
    expect("land that is there", f"forceload add {FIRST - WIDE} 0 {FIRST + WIDE * (PLAYERS + 1)} 15", "force loaded")
    program = tester.build()
    threads = ThreadPoolExecutor(PLAYERS)

    def comes(at):
        """A player, and how many logins it took: some break off if many come at once."""
        for tries in range(1, 6):
            player = tester.Player(program, server, who[at])
            until(30, lambda: player.process.poll() is not None or player.hears("health", seconds=0.1))  # noqa: B023
            if player.process.poll() is None:
                break
            time.sleep(1)
        return player, tries

    came = list(threads.map(comes, range(PLAYERS)))
    players = [player for player, _ in came]
    missing = [one.name for one in players if one.process.poll() is not None or not one.hears("health")]
    check(f"{PLAYERS} players are there", not missing, missing)
    report("     logins that broke off:", sum(tries - 1 for _, tries in came))
    why = [line for line in (server.folder / "players.log").read_text().splitlines() if "note: run with" not in line]
    report("     why:", why[:6])
    # Operators may use the commands. Their agents get nothing else of it.
    start = [server.say(f"op {one}") for one in who][0]
    for one in who:
        server.wait_for(f"Made {one} a server operator", 20, start)
    keys = {at: [(at + step) % KEYS for step in range(TRUSTS)] for at in range(PLAYERS)}
    few = [at for at in range(PLAYERS) if at % 5 == 0]

    def trusts(at):
        """All keys of a player, and the limit they give themselves."""
        player, well = players[at], True
        for key in keys[at]:
            start = len(player.heard)
            player.send(f"/soulmcp trust key{key}")
            told = player.hears("chat", "To agree, type", start, 20) or ""
            player.send(told.split("type ")[-1].strip())
            well = well and player.hears("chat", "on your behalf now", start, 20)
        if at in few:
            start = len(player.heard)
            player.send(f"//limit {LITTLE}")
            well = well and player.hears("chat", str(LITTLE), start, 20)
        return well

    check("each trusts several keys", all(threads.map(trusts, range(PLAYERS))), "not all could")

    def ticks():
        """How long the ticks of the last five seconds took."""
        well, told = eye.call("server_status")
        return told["last-5-seconds"] if well else {"p95-ms": 999, "wrong": told}

    time.sleep(5)
    report("     without builds:", ticks())

    def wool(at):
        """Another colour than the neighbours have, so that a build would change something there."""
        return ["white_wool", "red_wool", "blue_wool"][at % 3]

    def x(at):
        return FIRST + WIDE * at

    def builds(work):
        """One build for a player, over their region and half of those beside it, on a layer of its own."""
        at, step, layer = work
        y = GROUND + step * BUILDS + layer
        box = {"shape": "box", "from": [x(at) - 5, y, 0], "to": [x(at) + 14, y, 9], "pattern": wool(at)}
        start = time.monotonic()
        well, told = agents[keys[at][step]].call(
            "souledit_build", world="world", name=f"{at}-{y}", steps=[box], **{"for": who[at]}
        )
        while well and told.get("state") == "running":
            _, told = agents[keys[at][step]].call("jobs_wait", job=told["job"], seconds=50)
            well, told = told["state"] != "running" and told["state"] == "done", told.get("result", told)
        return at, well, told, time.monotonic() - start

    works = [(at, step, layer) for layer in range(BUILDS) for step in range(TRUSTS) for at in range(PLAYERS)]
    start = time.monotonic()
    done = list(threads.map(builds, works))
    took = time.monotonic() - start
    busy = ticks()
    report("     with builds:", busy)
    slowest = max(one[3] for one in done)
    report(f"     {len(works)} builds in {took:.1f} s, the slowest took {slowest:.1f} s")
    wrong = [one for one in done if one[0] not in few and not (one[1] and one[2]["changed"] == 100)]
    check("each builds in the own region only", not wrong, wrong[:3])
    left = [one for one in done if one[0] not in few and one[1]
            and {place["name"] for place in one[2]["owned"]} != {rows[one[0]][0], rows[one[0] + 2][0]}]  # fmt: skip
    check("and reads whose the rest is", not left, left[:3])
    short = [one for one in done if one[0] in few]
    report("     with a small limit:", str(short[0][1:3])[:300])
    check("a limit of their own counts", all(not well or told["changed"] <= LITTLE for _, well, told, _ in short), short[:3])

    layers = TRUSTS * BUILDS

    def blocks(at):
        corners = {"from": [x(at), GROUND, 0], "to": [x(at) + WIDE - 1, GROUND + layers - 1, 9]}
        return eye.call("world_blocks", **corners)[1]["counts"].get(wool(at), 0)

    many = [at for at in range(PLAYERS) if at not in few]
    there = {at: blocks(at) for at in many}
    check("all of it is there", set(there.values()) == {100 * layers}, there)
    before = {at: blocks(at) for at in few}

    # Half of them take theirs back, all at once.
    back = [at for at in many if at % 2]
    for at in back:
        players[at].send(f"//undo {layers}")
    check("//undo takes back all that was built for them", until(20, lambda: not any(map(blocks, back))), {at: blocks(at) for at in back})
    kept = {at: blocks(at) for at in many if at not in back} | {at: blocks(at) for at in few}
    right = all(count == (before[at] if at in few else 100 * layers) for at, count in kept.items())
    check("and nothing of others", right, kept)

    # One key less, and the others stay.
    at = many[0]
    players[at].send(f"/soulmcp trust key{keys[at][0]} no")
    refused = until(10, lambda: not builds((at, 0, 0))[1])
    check("a key that is not trusted any more", refused, "it builds on")
    check("the others still are", builds((at, 1, 0))[1], "they are not")
    gone = many[1 : PLAYERS // 5]
    for one in gone:
        players[one].leave()
    ended = until(20, lambda: not any(builds((one, 0, 0))[1] for one in gone))
    check("who leaves is built for no more", ended, "it builds on")
    listed = server.say("soulmcp trust")
    expected = PLAYERS * TRUSTS - 1 - len(gone) * TRUSTS
    line = server.wait_for(r"build on behalf of players: \d+", 10, listed)
    count = int(line.rsplit(": ", 1)[1].split(" ")[0])
    check(f"the console counts who trusts whom: {count}", count in (expected, KEYS), (line, expected))
    check("ticks go on", busy["p95-ms"] < 50, busy)
    for one in players:
        if one.process.poll() is None:
            one.leave()
    server.stop()
    wrong = [line for line in server.lines if re.search("panicked|leaked|ERROR", line)]
    check("a clean log", not wrong, wrong[:5])
    return server


if __name__ == "__main__":
    build(".", "native")
    trials(crowd, ["crowd"])
