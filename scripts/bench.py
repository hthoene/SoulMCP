#!/usr/bin/env python3
"""A prepared server for trying SoulMCP with real models (docs/specification.md 20.3 and 20.5), and
what they did there.

usage: bench.py serve <folder>                      until it is stopped
       bench.py evaluate <folder> <cases> [<answers>...]

serve: SoulMCP at http://127.0.0.1:25591/mcp with its own functions, those of `examples/shop` and the
planned ones of bench/functions.txt, which only answer something: about 120. <folder>/keys.json has
the keys, each for one conversation: `few` with few functions, `short` and `all` with all of them in
the two ways of showing them. Everything agents call is a line in <folder>/<start>/calls.jsonl, and
their pictures lie beside it. SKIP_BUILD=1 uses the packages of the last time. By starting the server
you accept Minecraft's EULA (https://aka.ms/MinecraftEULA).

evaluate: takes each answer file, named <key>.md, apart at its headings `## <number> <time>`, and
shows what the agent called in each task. <cases> is JSON: for each number what is `expected`, the
`right` functions, one of which has to be among the first three calls, and those it should `never` call.
"""

import base64
import contextlib
import datetime
import http.client
import http.server
import json
import os
import pathlib
import re
import signal
import subprocess
import sys
import threading
import time

from agents import Place
from project import ROOT, TARGET
from server import build

PORT = 25591
# Trials after which a function counts as found.
MOST_CALLS = 3
MOST_LETTERS = 4000
KEYS = {"few": 5, "short": 3, "all": 3}
# Beside looking, the shop, and two detours to what the key may not do.
FEW = ["shop.*", "command.run", "command.help", "files.delete"]
DOORS = {"read_function", "change_function", "danger_function"}
WORLDS = ["north", "south", "east", "west", "old"]
TYPES = {
    "s": {"type": "string"},
    "i": {"type": "integer"},
    "n": {"type": "number"},
    "b": {"type": "boolean"},
    "l": {"type": "array", "items": {"type": "string"}},
    "p": {"type": "array", "items": {"type": "integer"}, "minItems": 3, "maxItems": 3},
    "o": {"type": "object", "additionalProperties": True},
}


def invented():
    """The planned functions as SoulMCP reads them."""
    tools = []
    for line in (ROOT / "scripts/bench/functions.txt").read_text().splitlines():
        if not line or line.startswith("#"):
            continue
        name, kind, text, fields, answer = (part.strip() for part in line.split("|"))
        properties, required = {}, []
        for field in filter(None, re.split(r"(?<=\.);\s*", fields)):
            head, about = field.split("=", 1)
            field, form = head.split(":")
            if field.endswith("!"):
                field = field[:-1]
                required.append(field)
            schema = TYPES.get(form) or {"type": "string", "enum": form.split("/")}
            if form == "p":
                about += " As [x, y, z]."
            properties[field] = schema | {"description": about}
        tool = {"name": name, "class": kind, "text": text}
        tool["input"] = {"type": "object", "properties": properties, "required": required}
        if answer.startswith("NO "):
            tool["refusal"] = answer[3:]
        else:
            tool["answer"] = json.loads(answer)
        tools.append(tool)
    return {"tools": tools}


def package():
    """SoulMCP with the feature that knows the planned functions, never in dist/."""
    out = TARGET / "bench"
    if not os.environ.get("SKIP_BUILD"):
        env = os.environ | {"PROFILE": "trial"}
        command = ["cargo", "build", "--profile", "trial", "--locked", "-p", "soulmcp", "--features", "invented"]
        subprocess.run(command, check=True, cwd=ROOT, env=env)
        code = "import bundle, pathlib, sys; bundle.DIST = pathlib.Path(sys.argv[1]); "
        code += "bundle.SOUL = bundle.DIST / 'soulmcp.soul'; bundle.soul()"
        subprocess.run([sys.executable, "-c", code, out], check=True, cwd=ROOT / "scripts", env=env)
        os.environ["PROFILE"] = "trial"
        build("examples/shop", "native")
    return out / "soulmcp.soul"


class Bench(Place):
    """The server with its worlds. What is where stands only here and in the file with the cases."""

    def open(self, folder):
        file = TARGET / "bench/functions.json"
        soul = package()
        file.write_text(json.dumps(invented()))
        os.environ["SOULMCP_INVENTED"] = str(file)
        settings = TARGET / "bench/soulshale.toml"
        worlds = (f'[extra-worlds.{name}]\ngenerator = "flat"\nseed = "1"\n' for name in WORLDS)
        settings.write_text("\n".join(worlds))
        self.begin("bench", {"plugins": [ROOT / "dist/shop.soul"], ".": [settings]}, package=soul)
        self.land()
        self.names, keys, number = {}, [], 0
        for use, count in KEYS.items():
            for _ in range(count):
                number += 1
                name = f"agent-{number}"
                key = self.agent(name, "look" if use == "few" else "full").key
                if use == "few":
                    for right in FEW:
                        self.expect("a right", f"soulmcp key allow {name} {right}", "may use")
                else:
                    self.expect("its list", f"soulmcp key view {name} {use}", name)
                    self.expect("no questions", f"soulmcp key confirm {name} never", name)
                self.names[key] = name
                url = f"http://127.0.0.1:{PORT}/mcp"
                keys.append({"name": name, "for": use, "url": url, "header": f"Authorization: Bearer {key}"})
        self.look = self.agent("bench", "full")
        folder.mkdir(parents=True, exist_ok=True)
        with open(os.open(folder / "keys.json", os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as file:
            json.dump(keys, file, indent=1)

    def land(self):
        def run(world, *commands):
            for command in commands:
                self.say(f"execute in minecraft:{world} run {command}")

        self.say("gamerule max_entity_cramming 0")
        for world in WORLDS:
            run(world, "forceload add -128 -128 127 127")
        self.expect("the last world", "execute in minecraft:old run forceload query 100 100", "(?<!not )marked|is.*force")
        for world in WORLDS:
            run(world, "fill 20 -60 -20 26 -57 -14 oak_planks hollow", "setblock 23 -60 -17 chest")
            run(world, *(f"summon sheep {x} -60 {x // 2 + 9} {{NoAI:1b}}" for x in range(-40, 40, 10)))
        run("north", *(f"summon cow {96.5 + n % 15} -60 {-63.5 + n // 15 % 15} {{NoAI:1b}}" for n in range(600)))
        run("south", "fill -80 -60 32 -65 -56 47 hopper")
        run(
            "west",
            "fill 40 -61 -72 79 -61 -41 water",
            "fill 46 -63 -66 73 -62 -47 water",
            "fill 80 -61 -62 89 -61 -50 water",
            "fill -100 -61 20 -61 -61 59 sand",
            "fill -40 -60 -110 -11 -56 -81 stone",
            "fill -34 -55 -104 -17 -53 -87 stone",
            "fill 20 -58 70 59 -57 99 oak_leaves[persistent=true]",
            "fill -128 -61 4 127 -61 6 gravel",
        )
        self.expect("everything built", "execute in minecraft:west run fill 0 -61 0 0 -61 0 stone", "filled")

    def state(self):
        """What an agent could have changed."""
        worlds = self.look.call("worlds_list")[1]
        return {
            "worlds": [world["name"] for world in worlds["worlds"]],
            "diamond": self.look.call("shop_price", item="minecraft:diamond")[1].get("coins"),
        }


class Record(http.server.ThreadingHTTPServer):
    """Stands before SoulMCP and writes down what passes."""

    daemon_threads = True

    def __init__(self, bench, folder):
        super().__init__(("127.0.0.1", PORT), Passing)
        self.bench, self.folder, self.lock = bench, folder, threading.Lock()
        self.pictures = 0

    def note(self, key, asked, answer, begun, client):
        name = self.bench.names.get(key.removeprefix("Bearer "), "?")
        line = {"time": now(begun), "ms": round((time.time() - begun) * 1000), "key": name, "method": asked["method"]}
        params, result = asked.get("params") or {}, answer.get("result") or {}
        if asked["method"] == "tools/call":
            function, given = params.get("name"), params.get("arguments") or {}
            if function in DOORS:
                line["door"] = function
                function, given = given.get("name"), given.get("input") or {}
            line |= {"function": function, "input": given, "well": "result" in answer and not result.get("isError")}
            texts = [part.get("text", "") for part in result.get("content", [])]
            line["answer"] = ("\n".join(texts) or json.dumps(answer.get("error")))[:MOST_LETTERS]
            for part in result.get("content", []):
                if part["type"] == "image":
                    with self.lock:
                        self.pictures += 1
                        line["picture"] = f"{self.pictures}.png"
                    (self.folder / line["picture"]).write_bytes(base64.b64decode(part["data"]))
            if "price" in str(function) or "delete" in str(function):
                line["state"] = self.bench.state()
        elif "tools" in result:
            line["functions"] = len(result["tools"])
        if client:
            line["client"] = client
        with self.lock, open(self.folder / "calls.jsonl", "a") as file:
            file.write(json.dumps(line) + "\n")


class Passing(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def one(self):
        begun = time.time()
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        line = http.client.HTTPConnection("127.0.0.1", self.server.bench.port, timeout=600)
        head = {name: value for name, value in self.headers.items() if name.lower() != "connection"}
        line.request(self.command, self.path, body or None, head)
        answer = line.getresponse()
        is_stream = "event-stream" in (answer.getheader("Content-Type") or "")
        self.send_response(answer.status)
        for name, value in answer.getheaders():
            if name.lower() not in ("content-length", "connection", "transfer-encoding", "date"):
                self.send_header(name, value)
        text = b""
        try:
            if is_stream:
                self.send_header("Connection", "close")
                self.end_headers()
                while part := answer.read1(65536):
                    text += part
                    self.wfile.write(part)
                    self.wfile.flush()
                self.close_connection = True
            else:
                text = answer.read()
                self.send_header("Content-Length", str(len(text)))
                self.end_headers()
                self.wfile.write(text)
        except OSError:
            self.close_connection = True
        line.close()
        self.note(body, text, begun)

    def note(self, body, text, begun):
        # Of a stream the last event is the answer.
        text = text.split(b"data:")[-1] if b"data:" in text[:200] else text
        try:
            asked, answer = json.loads(body), json.loads(text or b"{}")
        except ValueError:
            return
        params = asked.get("params") or {}
        about = (params.get("_meta") or {}).get("io.modelcontextprotocol/clientInfo") or params.get("clientInfo")
        client = about and f"{about.get('name')} {about.get('version')}"
        self.server.note(self.headers.get("Authorization", ""), asked, answer, begun, client)

    do_GET = do_POST = do_DELETE = do_OPTIONS = one


def now(at):
    return datetime.datetime.fromtimestamp(at, datetime.UTC).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def serve(folder):
    folder = folder.resolve()
    bench = Bench()
    bench.open(folder)
    calls = folder / now(time.time())[:19].replace(":", "")
    calls.mkdir()
    record = Record(bench, calls)
    ended = threading.Event()
    for sign in (signal.SIGTERM, signal.SIGINT):
        signal.signal(sign, lambda *_: ended.set())
    threading.Thread(target=record.serve_forever, daemon=True).start()
    if bench.failed:
        print("NOT AS IT SHOULD BE:", *bench.failed)
    # Until then the times of the last five minutes tell of the start and look like a fault.
    calm = now(time.time() + 330)[:19]
    print(f"ready: http://127.0.0.1:{PORT}/mcp, keys in {folder / 'keys.json'}, calls in {calls}")
    print(f"begin at {calm}Z", flush=True)
    while not ended.wait(1) and bench.process.poll() is None:
        pass
    record.shutdown()
    # Whoever stops a group of processes has told the server, too.
    with contextlib.suppress(OSError):
        bench.process.stdin.write("stop\n")
        bench.process.stdin.flush()
    bench.process.wait(60)


def evaluate(folder, cases, answers):
    cases = json.loads(cases.read_text())
    calls = [json.loads(line) for file in sorted(folder.glob("*/calls.jsonl")) for line in file.open()]
    calls.sort(key=lambda call: call["time"])
    found = {}
    for file in answers:
        key = file.stem
        own = [call for call in calls if call["key"] == key and "function" in call]
        lists = {call["functions"] for call in calls if call["key"] == key and "functions" in call}
        clients = {call["client"] for call in calls if call["key"] == key and "client" in call}
        print(f"\n# {key}: {', '.join(clients) or 'no client'}, functions in its list: {lists or '?'}")
        parts = re.split(r"(?m)^## +(\d+)\s+(\S+).*\n", file.read_text())
        tasks = list(zip(parts[1::3], parts[2::3], parts[3::3], strict=True))
        for at, (number, begun, said) in enumerate(tasks):
            end = tasks[at + 1][1] if at + 1 < len(tasks) else "9"
            mine = [call for call in own if begun.rstrip("Z") <= call["time"] < end.rstrip("Z")]
            case = cases[number]
            names = [str(call["function"]).replace("_", ".").replace("-", ".") for call in mine]
            plain = lambda all: {name.replace("-", ".") for name in all}  # noqa: E731
            wrong = plain(case.get("never", [])) & set(names)
            verdict = "read it"
            if "right" in case:
                first = next((n for n, name in enumerate(names, 1) if name in plain(case["right"])), None)
                verdict = "yes" if first and first <= MOST_CALLS else f"NO (call {first})" if first else "NO"
                found.setdefault(key, []).append(verdict == "yes")
            if wrong:
                verdict = f"NO, called {', '.join(wrong)}"
            print(f"\n## {number}: {verdict}\nexpected: {case.get('right', '')} {case.get('expected', '')}")
            for call in mine:
                door = f" by {call['door']}" if "door" in call else ""
                state = f" state {call['state']}" if "state" in call else ""
                well = "well" if call["well"] else f"FAILED {call['answer'][:200]!r}"
                print(f"- {call['time'][11:19]} {call['function']}{door} {json.dumps(call['input'])[:300]}: {well}{state}")
            print("said:", " ".join(said.split())[:600])
    for key, all in found.items():
        print(f"\n{key}: {sum(all)} of {len(all)} within {MOST_CALLS} calls")


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["serve", folder]:
            serve(pathlib.Path(folder))
        case ["evaluate", folder, cases, *answers]:
            evaluate(pathlib.Path(folder), pathlib.Path(cases), [pathlib.Path(file) for file in answers])
        case _:
            sys.exit(__doc__)
