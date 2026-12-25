#!/usr/bin/env python3
"""SoulMCP as agents see it, on a real server: both forms of the protocol, rights that change, the
lockout and the emergency stop.

usage: agents.py

Builds the package first; SKIP_BUILD=1 uses the one in dist/. By starting the server you accept
Minecraft's EULA (https://aka.ms/MinecraftEULA).
"""

import http.client
import json
import re
import socket
import threading
import time

from project import ROOT, TARGET
from server import Server, build, trials

NEW = "2026-07-28"
OLD = "2025-11-25"
META = "io.modelcontextprotocol/"


class Agent:
    """Speaks MCP with a key."""

    def __init__(self, port, key, version=NEW):
        self.port, self.key, self.version = port, key, version
        self.line = None

    def request(self, method, params=None, **others):
        """The connection with the answer to a request."""
        params = dict(params or {})
        head = {"Authorization": f"Bearer {self.key}", "Content-Type": "application/json"}
        head |= {"Accept": "application/json, text/event-stream", "MCP-Protocol-Version": self.version}
        if self.version == NEW:
            params["_meta"] = {f"{META}protocolVersion": NEW, f"{META}clientCapabilities": {}}
            head["Mcp-Method"] = method
            if "name" in params:
                head["Mcp-Name"] = params["name"]
        body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
        line = http.client.HTTPConnection("127.0.0.1", self.port, timeout=70)
        line.request("POST", "/mcp", body, head | others)
        return line, line.getresponse()

    def ask(self, method, params=None, **others):
        """The status and the message."""
        line, answer = self.request(method, params, **others)
        text = answer.read()
        line.close()
        return answer.status, json.loads(text) if text else None

    def functions(self):
        """What it is offered."""
        names, cursor = [], {}
        while True:
            _, message = self.ask("tools/list", cursor)
            names += [tool["name"] for tool in message["result"]["tools"]]
            if "nextCursor" not in message["result"]:
                return names
            cursor = {"cursor": message["result"]["nextCursor"]}

    def call(self, name, **given):
        """Whether it went well, and the answer: the data, or the text of an error."""
        _, message = self.ask("tools/call", {"name": name, "arguments": given})
        if "error" in message:
            return False, message["error"]["message"]
        result = message["result"]
        text = "\n".join(part.get("text", "") for part in result["content"])
        return not result.get("isError", False), result.get("structuredContent", text)


class Place(Server):
    """A server with SoulMCP on a port of its own."""

    def begin(self, name, files=None, settings=""):
        """With further `files`, as Server.start takes them, and further `settings`."""
        with socket.socket() as free:
            free.bind(("127.0.0.1", 0))
            self.port = free.getsockname()[1]
        TARGET.joinpath("server").mkdir(parents=True, exist_ok=True)
        own = TARGET / "server" / f"{name}-settings"
        own.mkdir(exist_ok=True)
        (own / "config.toml").write_text(f"[listen]\nport = {self.port}\n{settings}")
        files = dict(files or {})
        files["plugins"] = [ROOT / "dist/soulmcp.soul", *files.get("plugins", [])]
        self.start(name, files | {"plugins/soulmcp": [own / "config.toml"]})

    def agent(self, name, level, version=NEW):
        """An agent with a new key."""
        self.expect(f"a key for {name}", f"soulmcp key create {name} {level} other", f"{name} is made")
        text = (self.folder / "plugins/soulmcp/new-key.txt").read_text()
        return Agent(self.port, re.search(r"Bearer (\S+)", text)[1], version)

    def is_open(self):
        with socket.socket() as line:
            return line.connect_ex(("127.0.0.1", self.port)) == 0


def until(seconds, is_so):
    """Whether it comes true in time."""
    end = time.monotonic() + seconds
    while not (result := is_so()) and time.monotonic() < end:
        time.sleep(0.05)
    return result


def test(name):
    server = Place()
    server.begin(name)
    expect, check = server.expect, server.check
    check("without a key nothing listens", not server.is_open(), "the port is open")
    new, old = server.agent("new", "look"), server.agent("old", "look", OLD)
    check("with a key it listens", server.is_open(), "the port is closed")

    status, message = new.ask("server/discover")
    check("discover", status == 200 and NEW in message["result"]["supportedVersions"], message)
    status, message = old.ask("initialize", {"protocolVersion": OLD, "capabilities": {}, "clientInfo": {}})
    check("initialize", status == 200 and message["result"]["protocolVersion"] == OLD, message)
    for agent in (new, old):
        check(f"functions of {agent.version}", "me" in agent.functions(), agent.functions())
        well, told = agent.call("me")
        check(f"a call of {agent.version}", well and told["level"] == "look", told)
    status, message = new.ask("tools/list", **{"Mcp-Method": "tools/call"})
    check("a head that lies", status == 400 and message["error"]["code"] == -32020, message)
    status, message = new.ask("tools/list", Origin="https://example.com")
    check("a web page", status == 403, status)

    line, stream = new.request("subscriptions/listen", {"notifications": {"toolsListChanged": True}})
    heard = []
    threading.Thread(target=lambda: heard.extend(iter(stream.readline, b"")), daemon=True).start()
    check("listens", until(5, lambda: any(b"acknowledged" in text for text in heard)), heard)
    expect("a right less", "soulmcp key deny new me", "may no longer use me")
    check("hears of it", until(3, lambda: any(b"list_changed" in text for text in heard)), heard)
    check("does not see it any more", "me" not in new.functions(), new.functions())
    refused, unknown = new.call("me"), new.call("mo")
    check("cannot call it", not refused[0], refused)
    check("does not learn that it exists", refused[1].replace("me", "?") == unknown[1].replace("mo", "?"),
          (refused, unknown))  # fmt: skip

    expect("the emergency stop", "soulmcp stop", "Stopped")
    check("closes the port", until(5, lambda: not server.is_open()), "still open")
    server.stop()
    server.run()
    check("a restart does not end it", not server.is_open(), "the port is open")
    expect("its end", "soulmcp start", "connect")
    check("keys count again", until(5, server.is_open) and "me" in old.functions(), "no")
    (server.folder / "plugins/soulmcp/STOP").touch()
    check("the file stops, too", until(5, lambda: not server.is_open()), "still open")
    expect("its end, again", "soulmcp start", "connect")

    stranger = Agent(server.port, "soulmcp_nobody_nothing")
    codes = {stranger.ask("tools/list")[0] for _ in range(12)}
    check("wrong keys", codes <= {401, 429} and 401 in codes, codes)
    check("which do not shut out agents of this machine", "me" in old.functions(), "no")
    expect("no key", "soulmcp key remove old", "")
    expect("no key at all", "soulmcp key remove new", "")
    check("closed without a key", until(5, lambda: not server.is_open()), "still open")
    server.stop()
    server.check("a clean log", not [l for l in server.lines if re.search("panicked|leaked|ERROR", l)], "see the log")
    return server


if __name__ == "__main__":
    build(".", "native")
    trials(test, ["agents"])
