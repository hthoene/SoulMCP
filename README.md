<p align="center">
  <img src="docs/assets/logo.svg" width="112" alt="SoulMCP logo">
</p>

<h1 align="center">SoulMCP</h1>

<p align="center">
  <b>AI agents for Soulshale servers, on your terms.</b><br>
  Lets agents such as Claude Code and Codex look after a server through MCP, the protocol they know. A native plugin written in Rust.
</p>

<p align="center">
  <a href="https://github.com/hthoene/SoulMCP/releases"><img src="https://img.shields.io/github/v/release/hthoene/SoulMCP?sort=semver&label=release&color=e2ac3f" alt="Latest release"></a>
  <a href="https://github.com/hthoene/soulshale/releases"><img src="https://img.shields.io/badge/Soulshale-0.1.0--beta.42%20or%20newer-e2ac3f" alt="Needs Soulshale 0.1.0-beta.42 or newer"></a>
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
  <a href="#start-here">Start here</a> ·
  <a href="#two-kinds-of-questions">Questions</a> ·
  <a href="#what-is-there">What is there</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="#help">Help</a>
</p>

> [!WARNING]
> **SoulMCP is new and only for test servers.** It has been tried only there, and an agent can change and delete worlds with it. Do not use it on a server that matters to you. If something does not work as you expect, please [open an issue](https://github.com/hthoene/SoulMCP/issues).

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
- **Agents build** with SoulEdit, in one area if you want, and for a player who allows it with `/soulmcp trust`, exactly where that player may.
- **Much can be taken back:** a deleted world is kept for 30 days, changed files and settings return to what they were.
- **Everything is written down,** and `/soulmcp stop` cuts off all agents at once.
- **Other plugins add functions** without knowing SoulMCP: [the agreement](https://github.com/hthoene/SoulKit/blob/main/docs/tools.md).

## Start here

You need a test server with [Soulshale](https://github.com/hthoene/soulshale/releases) 0.1.0-beta.42 or newer, and [Claude Code](https://code.claude.com/docs) or [Codex](https://developers.openai.com/codex) on the same machine. For another machine see [here](docs/remote.md).

**1. Install the plugin.** Download `soulmcp.soul` from the [releases](https://github.com/hthoene/SoulMCP/releases), copy it into `plugins/` and restart the server. The one file is for Linux and macOS (x86_64 and ARM64) and for Windows (x86_64). The builds for Windows and macOS have hardly been tried yet.

**2. Choose what your agent may do,** and type one line on the console of the server. `helper` is the name of the agent, choose any.

| Your agent | For Claude Code | For Codex |
|---|---|---|
| **may do everything and never asks.** For a test server | `soulmcp key create helper full claude unlocked` | `soulmcp key create helper full codex unlocked` |
| **may do everything, but asks you before something dangerous.** For most servers | `soulmcp key create helper full claude` | `soulmcp key create helper full codex` |
| **only looks and changes nothing.** To get to know it | `soulmcp key create helper look claude` | `soulmcp key create helper look codex` |

In the game it is the same with `/` in front, but there is no `unlocked` and no `full`: only the console gives those.

**3. Connect your agent.** What it needs is now in the file `plugins/soulmcp/new-key.txt`, for 10 minutes. In the game you copy it with a click.

- **Claude Code:** the file has one command, `claude mcp add …`. Run it in a terminal, in the folder in which you will start `claude`. With `--scope user` behind `add` it counts in every folder.
- **Codex:** the file has three lines. Put them at the end of `~/.codex/config.toml`.

**4. Ask.** Start `claude` or `codex` and write, for example: *How is my Minecraft server doing?*

**5. If it shall never ask,** tell the program, too. Claude Code and Codex have [a question of their own](#two-kinds-of-questions), which SoulMCP cannot switch off.

You can change your mind at any time, without connecting again: [the guide](docs/guide.md#rights) says how.

## Two kinds of questions

**SoulMCP asks** before something dangerous: deleting a world, restarting the server, banning many players. Everybody in the game with the right `soulmcp.confirm` (operators have it) sees the question with buttons, and so does the console. The agent waits.

| Type this | It means |
|---|---|
| `/soulmcp yes 12` | yes, do exactly this. 12 is the number in the question |
| `/soulmcp yes 12 always` | yes, and this agent may use this function for an hour without asking |
| `/soulmcp no 12 not today` | no. The agent reads your reason |
| nothing | after 10 minutes it is a no |
| `soulmcp key ask-program helper on`, on the console | you can also answer in the window of Claude Code or Codex. Whoever sits there decides then |
| `soulmcp key unlock helper questions`, on the console | this agent never asks again. Only somebody who types there can do it |
| `/soulmcp key lock helper questions` | it asks again |

**To be honest:** without questions nobody stops a mistake. The agent deletes a world or bans everybody if it thinks that you want it, or if it falls for something a player has written. A deleted world can be brought back for 30 days; a sent message or a kick cannot. **And whoever may write files or install plugins can in effect do everything on your server,** which the level `full` includes: [more](docs/guide.md#files-and-plugins).

**Claude Code and Codex ask, too,** in their own window: may the agent use this tool at all? That comes from the program, whatever SoulMCP allows. To allow all functions of SoulMCP there for good:

- **Claude Code:** in `~/.claude/settings.json`. If the file has a `permissions` already, add the entry there.

  ```json
  { "permissions": { "allow": ["mcp__soulmcp__*"] } }
  ```

- **Codex:** in `~/.codex/config.toml`, right below the lines of SoulMCP.

  ```toml
  default_tools_approval_mode = "approve"
  ```

This does not switch off the questions of SoulMCP, and `unlocked` does not switch off those of the program. [More about both](docs/guide.md#questions).

## What is there

| You can ask your agent to | |
|---|---|
| say why the server is slow: which world, chunk, animal, block or plugin | there |
| read the log, explain errors, and wait for the next one | there |
| show a world from above, count blocks, find a place to build | there |
| load, change, delete and bring back worlds | there |
| look after players: message, kick, ban, whitelist, teleport | there |
| read the chat and answer in it | there |
| make a backup, restart the server, change its settings until the next restart | there |
| look up recipes, enchantments, blocks and items | there |
| find and correct mistakes in files and settings | there, with the level `full` |
| install a plugin or a new version | there, with the level `full`. It counts from the next restart on; a new one for Paper or Spigot can be loaded at once |
| switch plugins on and off, and say why one does not run | there |
| use functions of other plugins | there, for plugins that [offer some](https://github.com/hthoene/SoulKit/blob/main/docs/tools.md) |
| take back what it has done | there, for most of what it changes |
| run commands of the server and its plugins, under its own name | there, for [each command you allow](docs/guide.md#commands) |
| write data packs, also for dimensions, biomes and world generation, and switch them on and off | there, with the level `full` and [free commands](docs/guide.md#data-packs) |
| build | there, with [SoulEdit](docs/guide.md#building) |
| plan tasks | planned |

[All functions](docs/reference.md#functions-for-agents), with the level that has them. Keys, rights, limits, the log and the emergency stop are there, too, and agents [on other machines](docs/remote.md).

**If something goes wrong:** `/soulmcp stop` cuts off all agents at once, until `/soulmcp start`. `/soulmcp log` shows what they have done, and `/soulmcp undo` takes it back.

## Documentation

| Page | What is in it |
|---|---|
| [Guide](docs/guide.md) | Setting up, connecting, rights, questions, locks, what an agent sees |
| [Reference](docs/reference.md) | All commands, functions, permissions and settings |
| [Connecting from another machine](docs/remote.md) | The four ways, and certificates |
| [Specification](docs/specification.md) | How everything behaves, and what is planned |
| [Architecture](docs/architecture.md) | How it is built, and in which order |
| [Offering functions to agents](https://github.com/hthoene/SoulKit/blob/main/docs/tools.md) | For authors of plugins, in any language; [an example](examples/shop) |
| [Changelog](CHANGELOG.md) | What each version brings |

## More for your server

| | Plugin | What it brings |
|---|---|---|
| <img src="https://raw.githubusercontent.com/hthoene/SoulEdit/main/docs/assets/logo.svg" width="32" alt=""> | [SoulEdit](https://github.com/hthoene/SoulEdit) | World editing: selections, brushes, schematics and undo |
| <img src="https://raw.githubusercontent.com/hthoene/SoulGuard/main/docs/assets/logo.svg" width="32" alt=""> | [SoulGuard](https://github.com/hthoene/SoulGuard) | Region protection: who may build, use and fight where |
| <img src="https://raw.githubusercontent.com/hthoene/SoulPlots/main/docs/assets/logo.svg" width="32" alt=""> | [SoulPlots](https://github.com/hthoene/SoulPlots) | Plots: worlds in which every player gets a place of their own |
| <img src="https://raw.githubusercontent.com/hthoene/SoulWorlds/main/docs/assets/logo.svg" width="32" alt=""> | [SoulWorlds](https://github.com/hthoene/SoulWorlds) | Many worlds on one server, with portals and separate inventories |
| <img src="https://raw.githubusercontent.com/hthoene/SoulPanel/main/docs/assets/logo.svg" width="32" alt=""> | [SoulPanel](https://github.com/hthoene/SoulPanel) | Set up your plugins in the browser: type a command, open the link |

All of them work alone and know each other. More plugins: [soulshale.org/plugins](https://soulshale.org/plugins).

## Help

- [Report a problem](https://github.com/hthoene/SoulMCP/issues) or tell us what is missing
- [Discord](https://discord.soulshale.org): questions and news about Soulshale and its plugins

## For developers

```sh
scripts/quick-check.sh        # what a change can affect, before every push
scripts/check.sh              # everything
scripts/package.sh            # builds dist/soulmcp.soul for this machine
scripts/server.py run         # a server with SoulMCP
scripts/agents.py             # tries it on a real server as an agent does
scripts/hears.py              # events, resources and prompts, with players
scripts/places.py             # the functions of SoulGuard and SoulPlots, with their packages in SOULGUARD and SOULPLOTS
scripts/crowd.py              # 50 players and 10 agents that build for them at the same time
scripts/model.py              # a server for a real model, by hand
scripts/building.py           # with SoulEdit, SoulGuard and SoulPlots, whose packages SOULEDIT, SOULGUARD and SOULPLOTS name
scripts/together.py           # with all plugins of the family, whose packages are in the folder PLUGINS
scripts/extensions.py         # with examples/shop, native, as WASM and in Java (JAVA_HOME: a JDK 25)
scripts/bench.py              # worlds in which models can be tried; writes down what they call
```

The rules are in the [conventions](docs/CONVENTIONS.md). Shared building blocks for plugins are in [SoulKit](https://github.com/hthoene/SoulKit).

## Licence

[Apache License 2.0](LICENSE). SoulMCP is not affiliated with Mojang, Microsoft, Anthropic or OpenAI.
