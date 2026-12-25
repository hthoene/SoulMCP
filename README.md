<p align="center">
  <img src="docs/assets/logo.svg" width="112" alt="SoulMCP logo">
</p>

<h1 align="center">SoulMCP</h1>

<p align="center">
  <b>AI agents for Soulshale servers, on your terms.</b><br>
  Lets agents such as Claude Code and Codex look after a server through MCP, the protocol they know. A native plugin written in Rust.
</p>

<p align="center">
  <a href="CHANGELOG.md"><img src="https://img.shields.io/badge/state-in%20development-e2ac3f" alt="State: in development"></a>
  <a href="https://github.com/hthoene/soulshale/releases"><img src="https://img.shields.io/badge/Soulshale-0.1.0--beta.39%20or%20newer-e2ac3f" alt="Needs Soulshale 0.1.0-beta.39 or newer"></a>
  <img src="https://img.shields.io/badge/Minecraft-26.4.1-62b47a" alt="Minecraft 26.4.1">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache 2.0"></a>
</p>

<p align="center">
  <a href="https://soulshale.org"><img src="https://img.shields.io/badge/website-soulshale.org-e2ac3f" alt="Website of Soulshale"></a>
  <a href="docs/reference.md"><img src="https://img.shields.io/badge/docs-in%20this%20repository-e2ac3f" alt="Documentation"></a>
  <a href="https://discord.soulshale.org"><img src="https://img.shields.io/badge/Discord-join-5865f2?logo=discord&logoColor=white" alt="Discord"></a>
</p>

<p align="center">
  <a href="#what-it-does">What it does</a> ·
  <a href="#what-is-there">What is there</a> ·
  <a href="#try-it">Try it</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="#help">Help</a>
</p>

> [!WARNING]
> **SoulMCP is being built, and there is no release yet.** What is on `main` works, but has been tried only on test servers, and an agent can change and delete worlds with it. Do not use it on a server that matters to you.

> **Built with AI.** SoulMCP is developed with AI. A person decides what is built and what is released, and every change has to pass the automatic checks first.

## What it does

You ask your agent why the server is slow, or have it delete a world nobody needs. SoulMCP gives it the functions for that and makes sure that it does no more than you allow.

```text
SoulMCP » The agent helper waits for you:
  Delete the world old: 120 MB, nobody is in it.
  It is kept until 2027-01-24, and can be
  brought back until then. (yes, no, details)
```

- **Off until you want it:** without a key nothing listens, and with one only programs on the same machine reach it.
- **Each agent has a key of its own** with a level and rights for single functions, and sees nothing else.
- **A person agrees** before something dangerous happens, in the game or on the console. The question says what exactly would happen.
- **Much can be taken back:** a deleted world is kept for 30 days, changed settings of a world return to what they were.
- **Everything is written down,** and `/soulmcp stop` cuts off all agents at once.
- **Other plugins add functions** without knowing SoulMCP: [the agreement](https://github.com/hthoene/SoulKit/blob/main/docs/tools.md).

## What is there

| Area | State |
|---|---|
| Keys, levels, rights, limits, log, emergency stop | there |
| Questions to a person, long work as jobs, taking things back | there |
| The server: how it is doing, where it is crowded | there |
| Worlds: list, map from above, load, change, delete | there |
| Functions of other plugins | there |
| Looking at single blocks and entities | being built |
| Players and chat | being built; the list of players is there |
| Log file, backups, restart, settings of the server | being built |
| Commands under the agent's own name | waits for Soulshale |
| [Agents on other machines](docs/remote.md): SSH tunnel, private network, proxy or a certificate of yours | there |

[All functions](docs/reference.md#functions-for-agents), with the level that has them.

## Try it

You need a test server with [Soulshale 0.1.0-beta.39](https://github.com/hthoene/soulshale/releases) or newer.

1. **Build it:** `scripts/package.sh` makes `dist/soulmcp.soul`. That needs [Rust](https://rustup.rs) (the toolchain of `rust-toolchain.toml` installs itself), git, bash and Python 3.11 or newer.
2. **Install it:** copy the file into `plugins/` and restart the server.
3. **Make a key:** `/soulmcp key create helper look claude` prints the finished line for Claude Code; `codex` and `other` work, too.
4. **Ask your agent** how the server is doing.
5. **Allow more** if you like: `/soulmcp key level helper operate`. `/soulmcp key rights helper` shows what the key may do now.

| Level | For |
|---|---|
| `look` | Looking: state, players, worlds, map |
| `moderate` | `look`, and players and chat |
| `build` | `look`, and building, time and weather |
| `operate` | Both, and worlds, backups and settings |
| `full` | Every function, also those that plugins add later. Private data and passwords stay hidden, and danger asks a person, until you lift that lock |
| `none` | Nothing but what you allow one by one |

**Everything, if you want it:** `/soulmcp key unlock helper all` on the console lifts all locks of a key: it asks nobody any more, sees passwords and private data, and has no limits. The console says what each means, one can be lifted alone (`questions`, `secrets`, `private`, `limits`), and `/soulmcp key lock helper all` puts them back.

Levels already have their place for functions that are still being built.

**Settings** are in `plugins/soulmcp/config.toml`; `/soulmcp reload` reads them again.

## Documentation

| Page | What is in it |
|---|---|
| [Reference](docs/reference.md) | All commands, functions, permissions and settings |
| [Connecting from another machine](docs/remote.md) | The four ways, and certificates |
| [Specification](docs/specification.md) | How everything behaves, and what is planned |
| [Architecture](docs/architecture.md) | How it is built, and in which order |
| [Offering functions to agents](https://github.com/hthoene/SoulKit/blob/main/docs/tools.md) | For authors of plugins, in any language; [an example](examples/shop) |
| [Changelog](CHANGELOG.md) | What has been built |

## More for your server

| | Plugin | What it brings |
|---|---|---|
| <img src="https://raw.githubusercontent.com/hthoene/SoulEdit/main/docs/assets/logo.svg" width="32" alt=""> | [SoulEdit](https://github.com/hthoene/SoulEdit) | World editing: selections, brushes, schematics and undo |
| <img src="https://raw.githubusercontent.com/hthoene/SoulGuard/main/docs/assets/logo.svg" width="32" alt=""> | [SoulGuard](https://github.com/hthoene/SoulGuard) | Region protection: who may build, use and fight where |
| <img src="https://raw.githubusercontent.com/hthoene/SoulPlots/main/docs/assets/logo.svg" width="32" alt=""> | [SoulPlots](https://github.com/hthoene/SoulPlots) | Plots: worlds in which every player gets a place of their own |

All of them work alone and know each other. More plugins: [soulshale.org/plugins](https://soulshale.org/plugins).

## Help

- [Report a problem](https://github.com/hthoene/SoulMCP/issues) or tell us what is missing
- [Discord](https://discord.soulshale.org): questions and news about Soulshale and its plugins

## For developers

```sh
scripts/quick-check.sh        # what a change can affect, before every push
scripts/check.sh              # everything
scripts/server.py run         # a server with SoulMCP
scripts/agents.py             # tries it on a real server as an agent does
scripts/extensions.py         # with examples/shop, native, as WASM and in Java (JAVA_HOME: a JDK 25)
scripts/bench.py              # worlds in which models can be tried; writes down what they call
```

The rules are in the [conventions](docs/CONVENTIONS.md). Shared building blocks for plugins are in [SoulKit](https://github.com/hthoene/SoulKit).

## Licence

[Apache License 2.0](LICENSE). SoulMCP is not affiliated with Mojang, Microsoft, Anthropic or OpenAI.
