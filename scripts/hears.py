#!/usr/bin/env python3
"""Events, resources and prompts on a real server, with players: what an agent is told by itself, and that
it ends at once when the right for it does.

usage: hears.py

Builds the package first; SKIP_BUILD=1 uses that in dist/. By starting the server you accept Minecraft's
EULA (https://aka.ms/MinecraftEULA).
"""

import re
import time
from concurrent.futures import ThreadPoolExecutor

import tester
from agents import OLD, Agent, Place, until
from server import build, trials


def hears(name):
    """Two agents wait while players come, speak, type, die and leave."""
    server = Place()
    server.begin(name, settings="[limits]\nrequests-a-minute = 0\ncalls-a-minute = 0\ncalls-at-once = 0\n")
    program, check, expect = tester.build(), server.check, server.expect
    ear, eye = server.agent("ear", "moderate"), server.agent("eye", "look")
    threads = ThreadPoolExecutor()
    marks = {}

    def look(agent, *kinds, seconds=0):
        """What is new for this agent since it was asked last."""
        after = {"after": marks[agent]} if agent in marks else {}
        well, told = agent.call("events_wait", kinds=list(kinds), seconds=seconds, **after)
        check(f"events_wait {kinds}", well and not told.get("missed"), told)
        marks[agent] = told["last"]
        return [(one["kind"], one["fields"], one["time"]) for one in told["events"]], told

    def told_soon(what, agent, *kinds, does):
        """Lets something happen while the agent waits, and answers what it hears."""
        waits = threads.submit(look, agent, *kinds, seconds=20)
        time.sleep(0.5)
        begin = time.monotonic()
        does()
        heard, told = waits.result()
        took = time.monotonic() - begin
        check(f"{what}: soon", heard and took < 5, (took, told))
        return (heard or [("", {}, "")])[0], told

    kinds = {one["kind"] for one in ear.call("events_wait")[1]["kinds"]}
    check("the kinds of one who reads the chat", {"players.joined", "chat.said", "jobs.changed"} <= kinds, kinds)
    kinds = {one["kind"] for one in eye.call("events_wait")[1]["kinds"]}
    check("of one who does not", "chat.said" not in kinds and "server.slow" in kinds, kinds)
    well, told = eye.call("events_wait", kinds=["chat.said"])
    check("it cannot wait for that", not well and "no kind chat.said" in told, told)

    everything = ("players.*", "chat.said")
    look(ear, *everything)
    look(eye, "players.*")
    players = {}

    def comes(who):
        players[who] = tester.Player(program, server, who)

    (kind, fields, when), _ = told_soon("Ann comes", ear, *everything, does=lambda: comes("Ann"))
    right = kind == "players.joined" and fields["player"] == "Ann" and fields["first"] and fields["online"] == 1
    check("who comes", right and len(when) == 10, (kind, fields, when))
    ann = players["Ann"]
    check("she is here", ann.hears("at"), ann.heard)
    (kind, fields, when), told = told_soon(
        "Ann speaks", ear, "chat.said", does=lambda: ann.send("say hello from 198.51.100.7")
    )
    check("what she says", fields == {"player": "Ann", "text": "hello from <address 1>"} and len(when) == 20, fields)
    check("is marked as hers", told["events"][0]["foreign"], told)
    # So that the server lets her go on typing.
    time.sleep(1)
    (kind, fields, _), told = told_soon(
        "Ann types", ear, "players.commanded", does=lambda: ann.send("/msg Ann secret-one")
    )
    check("her words are hidden", kind == "players.commanded" and "secret" not in str(told), told)
    check("and marked", told["events"][0]["foreign"], told)
    (kind, fields, _), _ = told_soon("Ann dies", ear, "players.died", does=lambda: server.say("kill Ann"))
    check("who dies", kind == "players.died" and fields["player"] == "Ann" and "killer" not in fields, fields)
    grant = "advancement grant Ann only minecraft:story/mine_stone"
    (kind, fields, _), _ = told_soon("an advancement", ear, "players.advanced", does=lambda: server.say(grant))
    check("which one", fields == {"player": "Ann", "advancement": "minecraft:story/mine_stone"}, fields)

    heard, told = look(eye, "players.*")
    kinds = [kind for kind, _, _ in heard]
    right = kinds == ["players.joined", "players.commanded", "players.died", "players.advanced"]
    check("the other one heard it, too, without the chat", right and "hello" not in str(told), told)

    waits = threads.submit(eye.call, "events_wait", kinds=["players.left"], seconds=40)
    time.sleep(0.5)
    begin = time.monotonic()
    expect("the right goes", "soulmcp key deny eye players.list", "eye may no longer use")
    well, told = waits.result()
    check("who waits is sent away", not well and time.monotonic() - begin < 5, told)
    (kind, fields, _), _ = told_soon("Ann leaves", ear, "players.left", does=ann.leave)
    check("who leaves", kind == "players.left" and fields["online"] == 0, fields)
    comes("Ann")
    heard, _ = look(ear, "players.joined", seconds=20)
    check("not for the first time", heard and not heard[0][1]["first"], heard)

    # Bans, by an agent and by a person.
    look(eye, "players.banned")
    ban = lambda: ear.call("players_ban", players=["Rex"], reason="Spam", minutes=60)
    (kind, fields, _), _ = told_soon("an agent bans", eye, "players.banned", does=ban)
    right = (fields["player"], fields["lifted"], fields["by"], fields["reason"]) == ("Rex", False, "ear (AI agent)", "Spam")
    check("who, by whom and why", right and "until" in fields and "address" not in fields, fields)
    (kind, fields, _), _ = told_soon("a person lifts it", eye, "players.banned", does=lambda: server.say("pardon Rex"))
    check("it is lifted", fields["player"] == "Rex" and fields["lifted"], fields)
    ban = lambda: server.say("ban-ip 198.51.100.9 Bots")
    (kind, fields, _), _ = told_soon("an address", eye, "players.banned", does=ban)
    check("it is hidden", fields["address"] == "<address 1>" and "player" not in fields, fields)
    server.expect("its right goes", "soulmcp key deny eye players.bans", "eye may no longer use")
    well, told = eye.call("events_wait", kinds=["players.banned"], seconds=0)
    check("no bans without the right to read them", not well and "no kind players.banned" in told, told)

    # A question, and what becomes of it.
    boss = server.agent("boss", "operate")
    look(boss, "jobs.changed", "server.*")
    job = boss.call("server_restart", reason="Try it", seconds=300)[1]
    check("a question", job.get("state") == "waiting for a person", job)
    say = f"soulmcp yes {job.get('job')}"
    (kind, fields, _), _ = told_soon("a yes", boss, "jobs.changed", does=lambda: server.say(say))
    check("it goes on", kind == "jobs.changed" and fields["state"] in ("running", "done"), fields)
    marks[boss] -= 1
    heard = []
    until(10, lambda: heard.extend(look(boss, "jobs.changed", "server.restart", seconds=2)[0]) or len(heard) >= 2)
    check("it is done, and planned", {"jobs.changed", "server.restart"} <= {kind for kind, _, _ in heard}, heard)
    server.say("soulshale restart cancel")
    server.say("restart cancel")

    beside(server, ear, eye)
    polls(server, ear)
    server.stop()
    check("a clean log", not [l for l in server.lines if re.search("panicked|leaked|ERROR", l)], "see the log")
    return server


def beside(server, ear, eye):
    """What can be read by an address, and the tasks a person picks, in both forms of the protocol."""
    check = server.check
    for agent in (ear, Agent(ear.port, ear.key, OLD)):

        def ask(method, **params):
            message = agent.ask(method, params)[1]
            return message.get("result", message)

        found = [one["uri"] for one in ask("resources/list")["resources"]]
        for uri in found:
            read = ask("resources/read", uri=uri)
            check(f"{agent.version} {uri}", read.get("contents"), str(read)[:900])
        check("ours are there", {"soulmcp://server/status", "soulmcp://log/latest", "soulmcp://map"} <= set(found), found)
        kinds = [part["mimeType"] for part in ask("resources/read", uri="soulmcp://map")["contents"]]
        check("the map is a picture", kinds == ["image/png", "application/json"], kinds)
        prompts = [one["name"] for one in ask("prompts/list")["prompts"]]
        check("tasks", prompts == ["lag", "check", "player"], prompts)
        text = ask("prompts/get", name="player", arguments={"name": "Ann"})["messages"][0]["content"]["text"]
        check("filled in", "What did the player Ann do?" in text and "{" not in text, text)
    uri = "soulmcp://players"
    check("without the right", eye.ask("resources/read", {"uri": uri})[1]["error"]["code"] == -32602, "it reads it")


def polls(server, ear):
    """The extension of MCP for events, and a stream that tells which kinds there are."""
    check = server.check
    ask = lambda method, **params: ear.ask(method, params)[1]  # noqa: E731
    more = ask("server/discover")["result"]["capabilities"]["extensions"]
    check("the extension is offered", "io.modelcontextprotocol/events" in more, more)
    first = ask("events/poll", name="players.joined", cursor=None)["result"]
    check("from now on", first["events"] == [] and first["nextPollMs"] > 0, first)
    ben = tester.Player(tester.build(), server, "Ben")
    check("Ben is here", ben.hears("at"), ben.heard)
    heard = ask("events/poll", name="players.joined", cursor=first["cursor"])["result"]
    check("who came since", [one["data"]["player"] for one in heard["events"]] == ["Ben"], heard)
    line, stream = ear.request("subscriptions/listen", {"notifications": {"eventsListChanged": True}})
    with ThreadPoolExecutor() as beside:
        waits = beside.submit(lambda: next(text for text in iter(stream.readline, b"") if b"events/list_changed" in text))
        time.sleep(0.5)
        server.say("soulmcp key deny ear players.list")
        check("other kinds now", waits.result(20), "nothing came")
    line.close()
    gone = ask("events/poll", name="players.joined", cursor=first["cursor"])
    check("nothing more without the right", gone.get("error", {}).get("code") == -32023, gone)


if __name__ == "__main__":
    build(".", "native")
    trials(hears, ["hears"])
