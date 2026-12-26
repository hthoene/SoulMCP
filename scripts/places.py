#!/usr/bin/env python3
"""The functions SoulGuard and SoulPlots offer to agents, with the real plugins: looking, claims, flags, work on
the ground that a person allows, and refusals.

usage: SOULGUARD=<package> SOULPLOTS=<package> places.py

Both can be the .soul or the .wasm (LAYER as in building.py). Builds the package of SoulMCP first; SKIP_BUILD=1 uses the one in dist/. By
starting the server you accept Minecraft's EULA (https://aka.ms/MinecraftEULA).
"""

import re

from building import NOBODY, begin
from server import build, trials

LOOKS = [f"soulguard.{one}" for one in ("place", "may", "flags")]
LOOKS += [f"soulplots.{one}" for one in ("areas", "plot", "plots", "flags")]


def places(name):
    server = begin(name, ["SOULGUARD", "SOULPLOTS"])
    server.expect("SoulPlots offers functions", "soulmcp functions soulplots", r"soulplots\.change . change")
    check, world = server.check, {"world": "world"}
    op, eye = server.agent("op", "full"), server.agent("eye", "look")
    for one in LOOKS:
        server.expect(one, f"soulmcp key allow eye {one}", "eye")
    def finish(what, well, told):
        """The end of a call, with the yes of a person if it asks."""
        if well and isinstance(told, dict) and told.get("state") == "waiting for a person":
            server.expect(f"{what}: a yes", f"soulmcp yes {told['job']}", "may go on")
        if well and isinstance(told, dict) and "job" in told and "state" in told:
            _, told = op.call("jobs_wait", job=told["job"], seconds=50)
            return told["state"] == "done", told.get("result", told)
        return well, told

    def call(what, function, right=lambda told: True, agent=op, **given):
        well, told = finish(what, *agent.call(function, **given))
        check(what, well and right(told), str(told)[:700])
        return told

    def refused(what, function, pattern, agent=op, **given):
        well, told = finish(what, *agent.call(function, **given))
        check(what, not well and re.search(pattern, str(told)), str(told)[:700])

    may = {"player": NOBODY, "deed": "break", **world}
    call("whose place", "soulguard_place", lambda told: told["regions"][0]["name"] == "home", eye, at=[205, 0, 205], **world)
    call("a stranger there", "soulguard_may", lambda told: not told["allowed"] and told["region"] == "home", eye, at=[205, 0, 205], **may)
    call("and elsewhere", "soulguard_may", lambda told: told["allowed"], eye, at=[500, 0, 500], **may)
    call("flags", "soulguard_flags", lambda told: any(one["name"] == "chest-access" for one in told["flags"]), eye, search="chest")
    refused("no such world", "soulguard_place", "nowhere", eye, world="nowhere", at=[0, 0, 0])
    call("areas", "soulplots_areas", lambda told: told["areas"][0]["area"] == "world", eye)
    call("a plot", "soulplots_plot", lambda told: told["plot"]["parts"] == ["1;1", "2;1"], eye, at=[10, 0, 10], **world)
    call("a road", "soulplots_plot", lambda told: told["here"] == "road", eye, at=[0, 0, 10], **world)
    call("flags of plots", "soulplots_flags", lambda told: any(one["name"] == "pvp" for one in told["flags"]), eye, search="pvp")

    # Each of these has just answered; what changes something does not exist for that key.
    refused("who looks changes nothing", "soulplots_change", "(?i)no function|does not exist|unknown|not found", eye, area="world", plot="1;1", alias="x")
    refused("and clears nothing", "soulplots_clear", "(?i)no function|does not exist|unknown|not found", eye, area="world", plot="1;1")

    area, inn = {"area": "world"}, {"area": "world", "plot": "3;3"}
    call("a claim", "soulplots_claim", lambda told: told["plot"] == "3;3", player=NOBODY, free=True, **inn)
    refused("a plot that is taken", "soulplots_claim", "3;3", player=NOBODY, free=True, **inn)
    refused("a claim for somebody who is away", "soulplots_claim", "game", plot="4;4", player=NOBODY, **area)
    call("a change", "soulplots_change", lambda told: told["changed"], trust=["*"], flags={"pvp": "true"}, alias="inn", **inn)
    as_set = lambda plot: (plot["trusted"], plot["flags"], plot["alias"]) == (["*"], {"pvp": "true"}, "inn")  # noqa: E731
    told = call("it is there", "soulplots_plot", lambda told: as_set(told["plot"]), versions=True, **inn)
    was = {"flags.pvp": told["plot"]["versions"]["flags.pvp"]}
    call("a change of what was seen", "soulplots_change", lambda told: told["changed"], flags={"pvp": "false"}, expects=was, **inn)
    refused("not of what is old", "soulplots_change", "not as it was seen", flags={"pvp": "true"}, expects=was, **inn)
    refused("a flag there is not", "soulplots_change", "flag", flags={"nope": "true"}, **inn)
    call("the list", "soulplots_plots", lambda told: len(told["plots"]) == 2, eye, owner=NOBODY)

    # Plot 3;3 begins at 58.
    server.expect("land there", "forceload add 50 50 90 90", "force loaded")
    server.expect("a block on it", "setblock 65 -59 65 gold_block", "Changed the block")
    gold = "block 65 -59 65 gold_block"
    refused("nobody's plot", "soulplots_clear", "(?i)owner|nobody", plot="7;7", **area)
    call("a preview", "soulplots_clear", lambda told: "is lost" in told["text"], preview=True, **inn)
    server.expect("the block is still there", f"execute if {gold}", "passed")
    call("clears", "soulplots_clear", lambda told: told["work"] == "clear", **inn)
    server.expect("the block is gone", f"execute unless {gold}", "passed")
    call("a claim beside", "soulplots_claim", plot="4;3", player=NOBODY, free=True, **area)
    call("joins", "soulplots_merge", lambda told: told["work"] == "merge", way="east", **inn)
    call("parts", "soulplots_unlink", lambda told: told["work"] == "unlink", **inn)
    call("deletes", "soulplots_delete", lambda told: told["work"] == "delete", **inn)
    call("free again", "soulplots_plot", lambda told: not told["plot"]["owned"], **inn)
    server.stop()
    bad = [line for line in server.lines if re.search("panicked|leaked|ERROR", line)]
    check("a clean log", not bad, bad[:5])
    return server


if __name__ == "__main__":
    build(".", "native")
    trials(places, ["places"])
