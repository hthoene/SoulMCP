# SoulMCP

Gives AI agents such as Claude Code and Codex access to a [Soulshale](https://soulshale.org) server, as a native plugin written in Rust. It speaks MCP, the protocol these programs know.

> [!WARNING]
> **This is a trial.** Agents connect with a key, but there are few functions yet, and all of them only read.

- **Off until you want it:** without a key nothing listens, and with one only programs on the same machine reach it.
- **Each agent has a key of its own** with a level and rights for single functions, and sees nothing else.
- **A person agrees** before something dangerous happens.
- **Other plugins add functions** without knowing SoulMCP: [the agreement](https://github.com/hthoene/SoulKit/blob/main/docs/tools.md).

The [reference](docs/reference.md) lists commands, permissions and settings, the [specification](docs/specification.md) says how everything behaves and what is planned, the [design](docs/architecture.md) how it is built.

## Building

`scripts/package.sh` makes `dist/soulmcp.soul`. Before a push, `scripts/quick-check.sh` checks what the change can affect; `scripts/check.sh` checks everything.

`scripts/server.py run` starts a server with it. `scripts/agents.py` tries it on a real server as an agent does. `scripts/extensions.py` tries it with [the example shop](examples/shop), which offers functions to agents as a native plugin, as WASM and in Java; for Java, `JAVA_HOME` names a JDK 25. `scripts/bench.py` serves prepared worlds in which models can be tried, and writes down what they call.

## Licence

[Apache-2.0](LICENSE)
