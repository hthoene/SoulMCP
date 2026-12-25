#!/usr/bin/env python3
"""SoulMCP and a plugin that offers functions to agents, on real servers: `examples/shop` as native
plugin, as WASM and in Java, each on a server of its own, side by side.

usage: extensions.py [native | wasm | java]...

Without a word all of them; Java only if JAVA_HOME names a JDK of version 25 or newer. Builds the
packages first; SKIP_BUILD=1 uses those in dist/. By starting the servers you accept Minecraft's EULA
(https://aka.ms/MinecraftEULA).
"""

import os
import pathlib
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import zipfile

from agents import Place, until
from project import ROOT, TARGET
from server import build, fetch, trials

KINDS = ["native", "wasm", "java"]
SHOP = ROOT / "examples/shop"
DIAMOND = "minecraft:diamond"
# The Open Bukkit Layer that runs plugins in Java, the one Soulshale 0.1.0-beta.39 installs, and the
# library by which such a plugin offers functions.
LAYER = "0.1.54"
LAYERS = {
    ("Linux", "x86_64"): ("x86_64-unknown-linux-gnu", "846638fba4f06f43182a696cff7e9b6ad54f3af515551976db20cb545294aaed"),
    ("Linux", "aarch64"): ("aarch64-unknown-linux-gnu", "90188da1c385049a59faad97773c3a260259b9e33f22d749661314f16566b67d"),
    ("Darwin", "arm64"): ("aarch64-apple-darwin", "47cbe1029d427804be60c04fb6699eb491bc78a58fe7d219053f5836f8d3f94d"),
    ("Darwin", "x86_64"): ("x86_64-apple-darwin", "e97684bb563a1b3b80e424d38f8e1b626687d162d26ecba329b6c326d242f464"),
}
LIBRARY = "ea9cfe91cae94e987bd78dd0130daf54f539380c85ff867fd178100a37f76f74"
LAYER_URL = f"https://github.com/hthoene/open-bukkit-layer/releases/download/v{LAYER}"
# What the plugin in Java is compiled against, out of the list the layer brings along.
NEEDED = re.compile(r"io\.papermc\.paper:paper-api|net\.kyori:")
JARS = "https://repo.papermc.io/repository/maven-public"


def java_layer():
    """The folder with the layer."""
    key = (platform.system(), platform.machine())
    if key not in LAYERS:
        sys.exit(f"no Open Bukkit Layer for {key}")
    system, sha256 = LAYERS[key]
    name = f"openbukkit-{LAYER}-{system}.tar.gz"
    folder = TARGET / f"openbukkit-{LAYER}"
    if not folder.exists():
        with tarfile.open(fetch(f"{LAYER_URL}/{name}", name, sha256)) as archive:
            archive.extractall(folder, filter="data")
    return folder / "openbukkit"


def java_plugin(layer):
    """Compiles the shop in Java, with the library in its jar."""
    name = f"openbukkit-plugin-apis-{LAYER}.jar"
    library = fetch(f"{LAYER_URL}/{name}", name, LIBRARY)
    path = [library]
    with zipfile.ZipFile(layer / "openbukkit.jar") as package:
        listed = package.read("libraries.txt").decode().splitlines()
    for group, name, version, sha256 in (re.split("[: ]", l)[:4] for l in listed if NEEDED.match(l)):
        file = f"{name}-{version}.jar"
        path.append(fetch(f"{JARS}/{group.replace('.', '/')}/{name}/{version}/{file}", file, sha256))
    out = TARGET / "java"
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    subprocess.run(
        [pathlib.Path(os.environ["JAVA_HOME"]) / "bin/javac", "--release", "21", "-nowarn", "-proc:none",
         "-cp", os.pathsep.join(map(str, path)), "-d", out, SHOP / "java/Shop.java"], check=True,
    )  # fmt: skip
    jar = TARGET / "Shop.jar"
    with zipfile.ZipFile(jar, "w") as package, zipfile.ZipFile(library) as shared:
        package.write(SHOP / "java/plugin.yml", "plugin.yml")
        for file in out.rglob("*.class"):
            package.write(file, file.relative_to(out))
        for name in shared.namelist():
            if name.endswith(".class"):
                package.writestr(name, shared.read(name))
    return jar


class Trial(Place):
    """A server with SoulMCP and one build of the shop."""

    def __init__(self, kind):
        files = {}
        match kind:
            case "native":
                files["plugins"] = [ROOT / "dist/shop.soul"]
            case "wasm":
                files["plugins/wasm"] = [ROOT / "dist/shop.wasm"]
            case "java":
                layer = java_layer()
                files["plugins"] = [layer, java_plugin(layer)]
        self.begin(f"extensions-{kind}", files)

    def turn(self, word):
        """Switches the shop `disable`d or `enable`d, and goes on when it is."""
        start = self.say(f"soulshale plugins {word} shop")
        # Of a plugin in Java the server says it the other way round.
        self.wait_for(rf"(?i)\bshop\b.* is {word}d|\b{word}d shop\b", 20, start)


def calls(server, agent):
    """What an agent can do in the shop, and what a person has to agree to."""
    check = server.check

    def price():
        return agent.call("shop_price", item=DIAMOND)

    check("offered", {"shop_price", "shop_set_price"} <= set(agent.functions()), agent.functions())
    check("the price", price() == (True, {"coins": 12.5}), price())
    well, told = agent.call("shop_price", thing=DIAMOND)
    check("a wrong field", not well and "thing" in str(told), told)
    well, told = agent.call("shop_set_price", item=DIAMOND, coins=20, preview=True)
    check("only looked at", well and told == {"before": 12.5, "coins": 20} and price()[1] == {"coins": 12.5}, told)
    well, told = agent.call("shop_set_price", item=DIAMOND, coins=20)
    check("a new price", well and told == {"before": 12.5, "coins": 20} and price()[1] == {"coins": 20}, told)
    well, told = agent.call("shop_set_price", item=DIAMOND, coins=-1)
    check("refused by the shop", not well and "0 or more" in str(told) and price()[1] == {"coins": 20}, told)

    start = len(server.lines)
    asked = agent.call("shop_set_price", item=DIAMOND, coins=5000)
    waits = asked[1]["state"] == "waiting for a person" and 500 < asked[1]["seconds-left"] <= 600
    check("waits for a person", waits and price()[1] == {"coins": 20}, asked)
    line = server.wait_for(r"helper waits for you", 5, start)
    server.expect(f"asks: {line}", "soulmcp status", "1 ")
    server.expect("a yes", "soulmcp yes 1", "may go on")
    check("runs after it", until(5, lambda: price()[1] == {"coins": 5000}), price())
    well, told = agent.call("jobs_wait", job=1)
    check("the agent hears of it", well and told["state"] == "done" and told["result"]["before"] == 20, told)


def test(server):
    expect, check = server.expect, server.check
    expect("found", "soulmcp functions shop", r"shop\.price . read")
    expect("what changes something", "soulmcp functions shop", r"shop\.set-price . change")
    helper = server.agent("helper", "none")
    expect("without a right", "soulmcp test helper shop.price", "helper and shop.price: no")
    expect("a right", "soulmcp key allow helper shop.*", r"may use shop\.\* now")
    expect("with it", "soulmcp test helper shop.price", "helper and shop.price: yes")
    calls(server, helper)

    server.turn("disable")
    expect("gone with the plugin", "soulmcp test helper shop.price", "no function shop.price")
    check("not offered any more", "shop_price" not in helper.functions(), helper.functions())
    server.turn("enable")
    expect("back with it, and the right still holds", "soulmcp test helper shop.price", "shop.price: yes")

    expect("shut out", "soulmcp allow-plugin shop no", "No agent gets functions of shop")
    expect("shut out, no function", "soulmcp test helper shop.price", "no function shop.price")
    server.turn("disable")
    server.turn("enable")
    expect("still shut out when it is back", "soulmcp functions shop", "agents: 0")
    expect("let in", "soulmcp allow-plugin shop", "The functions of shop count now")
    expect("let in, the function", "soulmcp test helper shop.price", "shop.price: yes")

    settings = next(
        file for file in (server.folder / "plugins/soulmcp").glob("*.toml") if "allow-plugin" in file.read_text()
    )
    text = settings.read_text()
    text = re.sub(r'(?m)^new = "all"', 'new = "ask"', text)
    settings.write_text(re.sub(r"(?m)^plugins = .*", "plugins = {}", text))
    server.say("soulmcp reload")
    expect("waits for a yes", "soulmcp functions", "shop offers functions, too")
    server.stop()
    if any(re.search(r"panicked|leaked", line) for line in server.lines):
        server.failed.append("the log")


def main():
    kinds = sys.argv[1:] or [k for k in KINDS if k != "java" or os.environ.get("JAVA_HOME")]
    if any(kind not in KINDS for kind in kinds):
        sys.exit(__doc__)
    build(".", "native")
    if wanted := [kind for kind in kinds if kind != "java"]:
        build("examples/shop", *wanted)

    def one(kind):
        server = Trial(kind)
        test(server)
        return server

    trials(one, kinds)


if __name__ == "__main__":
    main()
