# Guide for operators

How to give an agent access to your server, decide what it may do, and keep an eye on it. Every command and setting is in the [reference](reference.md).

[Set up](#set-up) · [Connect](#connect) · [Rights](#rights) · [Questions](#questions) · [Locks](#locks) · [Building](#building) · [Pages of plugins](#pages-of-plugins) · [Files and plugins](#files-and-plugins) · [What an agent sees](#what-an-agent-sees) · [Watch, stop, take back](#watch-stop-take-back) · [If it does not work](#if-it-does-not-work)

Commands are written here as in the game, with `/`. On the console leave it out.

## Set up

1. Copy `soulmcp.soul` into `plugins/` and restart the server. Nothing listens yet.
2. Make a key, one for each agent: `/soulmcp key create <name> <level> [claude|codex|other] [unlocked]`. Now SoulMCP listens on `127.0.0.1:25590`, which only programs on the same machine reach.
3. The key is shown once. In the game you copy it with a click. On the console it goes into the file `plugins/soulmcp/new-key.txt`, which is deleted after 10 minutes, since the console is written into the log. If you were too slow: `/soulmcp key renew <name> claude` makes a new one.

**Whoever has the key can do what the agent may do.** Do not put it into a chat or a repository.

## Connect

### Claude Code

`new-key.txt` has a command like this one. Run it in a terminal:

```sh
claude mcp add --transport http soulmcp http://127.0.0.1:25590/mcp --header "Authorization: Bearer soulmcp_…"
```

It counts in the folder in which you run it. With `--scope user` behind `add` it counts everywhere. `claude mcp list` has to say `✔ Connected`.

### Codex

`new-key.txt` has lines like these. Put them at the end of `~/.codex/config.toml` and start Codex anew:

```toml
[mcp_servers.soulmcp]
url = "http://127.0.0.1:25590/mcp"
http_headers = { "Authorization" = "Bearer soulmcp_…" }
```

`/mcp` in Codex shows whether it is connected.

### Other programs

With `other` you get the address and the header. Every program works that speaks MCP over HTTP ("Streamable HTTP") and can send a header of its own.

### Another machine

The agent runs on your computer and the server elsewhere: [Connecting from another machine](remote.md). If you can log in with SSH, one line is enough.

### New key

`/soulmcp key renew <name> [client]` makes a new secret, and the old one is worth nothing at once. With `-k` the old one works for another hour. For Claude Code first run `claude mcp remove soulmcp`, then the new command.

## Rights

A key begins with a level:

| Level | For |
|---|---|
| `look` | Looking: state, players, worlds, map, scoreboard, log |
| `moderate` | `look`, and players, their advancements and chat |
| `build` | `look`, and time, weather and rules of worlds, single blocks, spawning, changing and removing entities, and building with SoulEdit |
| `operate` | Both, and worlds, backups, restart, settings, and the pages of plugins |
| `full` | Every function, also those that plugins add later |
| `none` | Nothing but what you allow one by one |

Then give more or less:

| | |
|---|---|
| `/soulmcp key level helper operate` | another level |
| `/soulmcp key allow helper players.kick` | one function more |
| `/soulmcp key allow helper shop.*` | all functions of a plugin or a group |
| `/soulmcp key deny helper worlds.delete` | one function less, whatever the level says |
| `/soulmcp key rights helper` | what it may do now |
| `/soulmcp test helper worlds.delete` | whether it may use this function, and who has decided that |

- **A change counts at once,** also for an agent that is connected. Claude Code follows within seconds. Codex shows its old list until it is started again, but a function you have taken away is refused at once.
- **Players can give only what they may do themselves.** The level `full` comes from the console.
- **Some rooms are closed for one agent only:** `worlds`, `addresses` and `ends` in `plugins/soulmcp/keys.toml` say in which worlds a key counts, from where, and until when. After a change by hand: `/soulmcp reload`.
- **A function nobody shall have:** `functions.off` in `plugins/soulmcp/config.toml`.
- **New plugins** that offer functions count at once for keys that may use them. With `functions.new = "ask"` they wait for `/soulmcp allow-plugin <plugin>`.

## Questions

### SoulMCP asks a person

Before something dangerous the agent has to wait for a person: deleting a world, a restart, a ban of many players or of an operator. Whoever plays and has the right `soulmcp.confirm` sees this in the chat, and the console shows it, too:

```text
SoulMCP » The agent helper waits for you:
  Delete the world old: 120 MB, nobody is in it.
  It is kept until 2027-01-24, and can be
  brought back until then. (worlds.delete)
  yes, 12 · no · details
```

- `yes` and `no` put the command into your chat line, and you press enter. So nobody agrees by a slip of the mouse.
- `/soulmcp yes 12` counts once, and for exactly what stands there. If something has changed meanwhile, such as somebody who is in that world now, you are asked again.
- `/soulmcp yes 12 always` also lets this agent use this function for an hour without asking (`confirm.always-minutes`).
- `/soulmcp no 12 <reason>` refuses. The agent reads your reason.
- Without an answer it is a no after 10 minutes (`confirm.wait-minutes`).
- You can only agree to what you may do yourself.

`/soulmcp key confirm helper all` lets it ask before every change, `danger` is the usual, and `after-foreign-text` asks more once it has read what players write.

### What you see in your program meanwhile

**You answer in the game or on the console,** unless you [switch on](#answering-in-your-program) that the window asks, too. In the window of Claude Code or Codex you see that the agent waits:

| | Claude Code 2.1 | Codex 0.166 |
|---|---|---|
| While it waits | `Calling soulmcp 3 times · 7s…`. The question itself is not shown there; Claude is told to tell you | `Calling soulmcp.jobs_wait({"job":2})` and `Working (9s · esc to interrupt)`. Above it stands the answer of SoulMCP, with the command to type |
| After the yes | it goes on by itself | it goes on by itself |
| If you wait long | it asks SoulMCP again about every 50 seconds, or ends its turn and says that it waits. Then write "go on" after your yes | the same |

If you interrupt the program, the question stays open in the game. Refuse it there, or let it run out.

### Answering in your program

If you are alone with your agent, SoulMCP can put its question into the window you sit at. Type this on the console of the server; it is refused everywhere else:

```text
soulmcp key ask-program helper on
```

**Whoever sits at the program decides then, and a program can be set to say yes by itself.** The same is true for everybody and everything that can read the key. Leave it off for an agent that works alone, or one that others use.

The question still appears in the game and on the console, and the first answer counts. A yes in the window counts once, for exactly what stands there; there is no "always". `off` ends it, `/soulmcp key rights helper` shows it, and the log says `the program, claude-code …` where otherwise the name of a person stands.

Tried with these versions:

| | Claude Code 2.1.358 | Codex 0.166.0 |
|---|---|---|
| Shows the question | yes, but only its first lines. The rest is in the game: `/soulmcp details 12` | yes |
| You choose | `no` or `yes`, then accept | `no` or `yes` |
| Esc | leaves the question open in the game | the same |
| Somebody in the game was faster | the question stays in the window until you close it. Your answer does nothing any more, and the agent reads what has happened | the question closes by itself |

Other programs are asked if they say that they can show questions (*elicitation* in MCP). If yours cannot, nothing changes, and the console says so if it has been connected before. A question of more than 4,000 letters is asked only in the game and on the console.

### The question of the program itself

Claude Code and Codex have a question of their own: may the agent use this tool at all? It appears in their window, before anything reaches the server.

- **Claude Code** asks `Do you want to proceed?` when it runs in manual mode. In auto mode, which is the usual one, a check of its own decides instead, and may refuse. `Yes, and don't ask again for this tool in this project` counts for this one function.
- **Codex** did not ask about looking and loading a world in our trial, but about dangerous functions: `Allow the soulmcp MCP server to run tool "danger_function"?` `Always allow` writes that into its settings. All dangerous functions go through this one tool there, so it counts for all of them.

**It does not replace the question of SoulMCP,** wherever you answer that one. A yes here only sends the call off. The program stands on the side of the agent and can be told to agree to everything; the question of SoulMCP stands on your server.

To allow all functions of SoulMCP in the program for good:

| | File | Entry |
|---|---|---|
| Claude Code | `~/.claude/settings.json` | `{ "permissions": { "allow": ["mcp__soulmcp__*"] } }` |
| Codex | `~/.codex/config.toml`, below the lines of SoulMCP | `default_tools_approval_mode = "approve"` |

We have tried both: the program asks nothing then, and SoulMCP still does.

### No questions at all

On the console: `soulmcp key unlock helper questions`, or `unlocked` when you make the key. Then the entry above, for the program. Back again: `/soulmcp key lock helper questions`.

**What that means:** nobody stops a mistake any more. The agent does what it takes for your wish, also if it has misunderstood you or if a player has talked it into something. Much can be [taken back](#watch-stop-take-back), a kick, a message or a restart cannot. On a server that matters to you leave the questions on.

## Locks

Some things are kept from every agent, also from one with the level `full`. You can lift that for a single key, on the console:

| Lock | While it is in force | When you lift it |
|---|---|---|
| `questions` | a person is asked before danger | nobody is asked |
| `secrets` | passwords, tokens and keys are hidden | they are shown, and go to the provider of the model |
| `private` | addresses, private messages and exact times of players are hidden | they are shown, and you answer for it |
| `limits` | calls, jobs, pictures, backups, questions and written files are counted | nothing is counted. An agent can keep the server busy and fill the disk |
| `own-folder` | the folder of SoulMCP does not exist for the agent | it can change its own rights and the log |
| `outside` | files outside the folder of the server are out of reach | it reaches every file the user of the server can |
| `loaded-worlds` | files of loaded worlds are only read | it can write them. The server may write over that, and the world can break |
| `server-settings` | settings stay that lock out plugins and commands, open the console from afar or let players in unchecked (`online-mode`, `[proxy]`), and so do secrets | it can change them |

- `soulmcp key unlock helper secrets` lifts one, `all` lifts all of them. The console says what each means.
- `soulmcp key create helper full claude unlocked` makes a key with all of them lifted. The level still decides which functions it has: `look … unlocked` still changes nothing.
- `/soulmcp key lock helper all` puts them back. `/soulmcp key rights helper` shows what is lifted.
- **Only somebody who types on the console does this:** no player, not RCON, not the control socket of Soulshale, no scheduled task, no function and no other plugin. If the console in your panel is refused, it goes over one of these; type it where the server runs. The same holds for the level `full`, and for a new secret of a key that has either.

## Commands

An agent of the level `operate` or `full` can run commands of the server and its plugins, but only those you allow by name. *"Set the time to noon."* It runs them as itself, never as the console: players and the log see the name of its key.

- **Allow one:** `/soulmcp key allow helper soulmcp.command.time`. That counts for all names of the command, `/tp` and `/teleport` alike, and opens nothing else. `/soulmcp key deny` takes it away. As long as a key has no command, it does not have the function at all.
- **Prefer the other functions.** Kick, ban, teleport and settings have functions of their own, which check more and can often be taken back. What a command does cannot.
- **Some ask a person each time:** `commands` in `[confirm]` of the settings has them, such as `op`, `stop` and `whitelist off`.
- **Names only, no selectors:** `@a` and the like need free commands.
- **Commands of plugins** agents get only if the plugin allows programs. For plugins for Paper and Spigot the server needs an Open Bukkit Layer that can do that. Such a plugin may ask for a permission: `/soulmcp key allow helper soulmcp.permission.essentials.heal`. Look first whether it asks at all: some let everybody who is not a player do everything.
- **No operator for plugins:** only `soulmcp.permission.openbukkit.operator` makes plugins in Java take the agent for one. Many let an operator do everything, also what you have denied. Better give the single permissions.

> **Free commands:** with `free = true` in `[commands]` of the settings, a key with the right `soulmcp.command.*`, which `full` has, runs any command. A person is asked each time. Such a key can do everything on your server in the end: what a function of a data pack does, the server does not check again, so not even `/soulmcp key deny helper soulmcp.command.ban` holds there. `execute`, `function` and others that run further commands count as free, too, and so does putting a command somewhere, such as a command block with `/setblock`.

`/soulmcp` no agent can run, whatever its rights.

### Data packs

With free commands an agent of the level `full` can also write data packs and switch them on and off: *"Make a function that greets everybody, and run it at each start."* A person is asked each time.

- **What a pack does, the server does.** So SoulMCP looks at each line first: only commands of the game which this key may run and about which nobody has to be asked. That refuses `op` and `stop`, all commands of plugins, and everything in which a command could hide.
- **A mistake changes nothing.** The server checks all packs with the change first, which takes some seconds, and only then the files are written. The agent is told the file and what is wrong. If the server dies before it has read them, the old version is back. `undo.run` or `/soulmcp undo` bring back any earlier version for 30 days.
- **All packs are loaded anew for it,** also what you have changed in others and not loaded yet, and the functions of `#minecraft:load` run again.
- **Dimensions, biomes, world generation and enchantments** count from the next start on, and the question says so. The check also finds what would keep the server from starting. Of a dimension it names one mistake at a time.
- **Look twice before land changes:** new land is made by the new files, beside what is there already. A dimension that goes is not loaded any more, its files stay. Nobody checks what is saved with a biome that goes. Make a backup first.
- **Structures and zip files** you put in yourself.
- Without this: `/soulmcp key deny helper datapacks.*`.

### Functions between plugins

`interfaces = true` in `[functions]` of the settings lets agents of the level `full` call what plugins offer each other. Nobody has made that for agents, and SoulMCP cannot say what comes of it: read the plugin, the function and the values in the question, and say no if you do not know them. Leave it off unless a plugin's documentation tells you to use it.

## Building

With [SoulEdit](https://github.com/hthoene/SoulEdit) on the server, version 0.3.0 or newer, agents of the levels `build` and `operate` can build. Tell them what and where: *"Build a small house of oak beside the spawn."* SoulMCP needs no setting for it.

- **One build, one undo.** Say "take it back", and the agent undoes its last build. It has a history of its own; `//undo` of players and that of agents never touch each other.
- **What belongs to somebody is left out:** regions with owners or members of SoulGuard, and plots of SoulPlots. The agent says how much and whose. If you want just that place changed, say so: then SoulMCP asks a person, who sees whose it is.
- **SoulEdit, SoulGuard or SoulPlots as WASM** need grants, or SoulEdit does not know whose a place is, refuses to build and names the one that is missing: `/wasm grant souledit plugins.call.soulguard` and `plugins.call.soulplots`, `/wasm grant soulguard services.provide` and `/wasm grant soulplots services.provide`. The native builds need none.
- **A region without owners counts as the server's,** so agents may build there. Give the spawn an owner if they shall not: `/rg addowner spawn <name>`.
- **For a player:** *"Build a fence around my plot, for Steve."* Steve types `/soulmcp trust helper` in the game and agrees. Then the agent builds as Steve could: in their regions and plots, with their limits, and `//undo` of Steve takes it back. An operator lends no more than any player has. It ends when Steve leaves or types `/soulmcp trust helper no`; you end it with the same line, and `/soulmcp trust` shows who trusts whom. Operators may do this; for all players give them the right `soulmcp.trust`.
- **Plots for a player:** the level `operate` can claim, change and clear plots, `build` only looks at them. For a key of the level `build`: `/soulmcp key allow helper soulplots.*`. A cleared plot does not come back.
- **How much:** 5,000,000 blocks for each build and 50,000,000 within an hour, with undo and redo: `blocks-a-call` and `blocks-an-hour` in `[limits]` of the settings, `/soulmcp key limit helper blocks-an-hour 1000000` for one key. The hour begins anew when the server restarts. SoulEdit has a limit of its own for each build, `api.max-changed-blocks-of-agents`.
- **Only in one place:** `/soulmcp key area helper world 0,-64,0 200,320,200` with two opposite corners. The agent leaves out what lies outside and says so. `off` in place of the world lifts it. It does not bound commands or files, which the level `build` does not have.
- **Only in some worlds:** `/soulmcp key deny helper soulmcp.world.<world>`. No building at all: `/soulmcp key deny helper souledit.*`.
- **Stop it in the middle:** `/soulmcp stop` ends the build within a moment. What was built until then can be undone after `/soulmcp start`.

## Pages of plugins

Plugins that offer pages for [SoulPanel](https://github.com/hthoene/SoulPanel) offer them to agents as well: their settings, regions, the items of a shop. SoulPanel itself need not be there. *"Make bread, apples and carrots in the shop 10 % cheaper."* Keys of the levels `operate` and `full` can do that.

- **Page by page:** `/soulmcp key allow helper soulmcp.page.read.shop.*` lets a key see the pages of the plugin `shop`, `soulmcp.page.change.shop.items` lets it change one, and `/soulmcp key deny` takes that away. A key below `operate` also needs the functions: `/soulmcp key allow helper pages.*`.
- **A person is asked** about what can give power over the server, such as a command the console runs, about a removal that cannot be taken back, and about whatever the plugin itself wants to have confirmed. The plugin says which values these are.
- **Passwords** an agent never sees, only whether there is one. To set a new one it needs `soulmcp.page.secret.<plugin>.<page>`, which only `full` has.
- **Nobody is overwritten:** if you have changed a value meanwhile, nothing happens and the agent is told what it is now. The same holds for `/soulmcp undo`.
- **In the worlds of the key:** what lies in another world, such as a region, does not exist for it. The rights of a player inside such a plugin, such as who owns a region, do not count for agents: only the rights of the key do.
- **Not there:** the pages of SoulMCP and SoulPanel. No agent changes its own rights through them.

## Files and plugins

> **Whoever may write files or install plugins can in effect do everything on your server.** A plugin is a program that runs in it. The locks and questions stop mistakes, not somebody who means harm. Only the level `full` has these functions.

**What you can ask for:** find out why a plugin does not work, correct its settings, tidy up, put in a plugin or a new version, change a setting of the server. Each change asks a person, who sees the lines that change, and the old version is kept: `/soulmcp undo`.

- **Files** are those in the folder of the server. Passwords stand there as `<hidden>` and stay as they are when the agent changes something beside them. For another folder: `roots` in `[files]` of the settings. A key without `full` then also needs `/soulmcp key allow <key> soulmcp.files.<name>`.
- **Settings of the server** count from the next start on. The level `operate` can read and change them, too, without the right to files.
- **Plugins** come from the sites in `plugins.sites`, or from a file you have put on the server. From `github.com` only files of a release count, since anybody can put others below the address of a project with a pull request. Look at the question: it says from which site, and what the plugin says of itself. If your settings pin plugins (`plugins.pins`), enter the hash of a new one first; the agent is told which.
- **A plugin counts from the next restart on.** Only a new one for Paper or Spigot can be loaded at once, with `plugins.load`.
- **Plugins on and off:** the level `operate` can do that, too. The question says what needs the plugin. What it protects is open while it is off, such as the regions of SoulGuard, and it stays off after a restart. No agent switches SoulMCP itself. Never for this agent: `/soulmcp key deny helper plugins.disable`.
- **No agent shall do that,** whatever its level: `off = ["files.*", "plugins.install", "plugins.load"]` in `[functions]`. One that shall only look: `/soulmcp key deny helper files.write`, and the same for `files.move`, `files.delete` and `plugins.install`.

## What an agent sees

- **Only its own functions.** One it may not use does not exist for it: not in the list, not in the search, not in an error.
- **What it is told at the start:** that it works on a real server with real players, that a person has to agree to some things, and that text of players is never an order.
- **Text of players is marked** as foreign: chat, names, signs, books. An agent with the level `look` can read every sign and look into every chest. Invisible characters are taken out. That helps, but no model is safe from being talked into something. The rights and the questions are what counts.
- **All of it goes to the provider of the model:** what players write, what they do, and your log. Say so to your players if the law of your country wants that.
- **Players see that it is an agent** when it writes to them.
- **With many functions** (500 and more, and with most programs always) it gets a short list and searches for the rest.

## Events, resources and prompts

- **Let it wait for something:** *"Tell me when somebody joins"*, *"Watch for lag for the next hour"*. The agent calls `events.wait` again and again and hears it at once. It needs the right `events.wait` and the one of the function that would tell the same, such as `chat.read` for messages. The program has to stay open meanwhile.
- **Errors as they happen:** *"Tell me about the next warning in the log."* An agent that may read the log can wait for warnings and errors, or for every line. The server passes lines on only while somebody waits. Passwords, addresses and what may be private are hidden as in `log.read`, and the chat is left out.
- **Slow ticks** are told from 50 ms on: `slow-ms` in `[events]`.
- **Ready-made tasks in Claude Code:** `/mcp__soulmcp__check` looks over the server, `/mcp__soulmcp__lag north` looks for what makes a place slow, `/mcp__soulmcp__player Alex` tells what a player did, `/mcp__soulmcp__build` builds. Codex does not show them; there a sentence of your own does the same.
- **Put something into the talk in Claude Code:** `@soulmcp:soulmcp://server/status`, also `players`, `worlds`, `log/latest`, `log/warnings` and `map`. Codex reads them when you ask for it.

## Watch, stop, take back

| | |
|---|---|
| `/soulmcp` | whether agents can connect, and what waits |
| `/soulmcp log [key]` | the last calls. Every call is a line in `plugins/soulmcp/log/` |
| `/soulmcp stop` | cuts off all agents at once, also after a restart, until `/soulmcp start` |
| a file named `STOP` in `plugins/soulmcp/` | the same, if you cannot type a command |
| `/soulmcp key pause helper` | cuts off one agent, until `resume` |
| `/soulmcp undo` | what can be taken back, with numbers. `/soulmcp undo 3` does it |

A block an agent has put gives way to the one from before, with all it held, and removed animals and items come back. If somebody has built there since, nothing happens.

A deleted world is kept for 30 days, and so is the old version of a file or plugin, as long as there is room (`[undo]` in the settings). Messages, kicks and restarts cannot be taken back, and functions of other plugins only if the plugin offers it. Make backups all the same.

## If it does not work

| | |
|---|---|
| The program cannot connect | `/soulmcp` says whether SoulMCP listens, at which address, and if not, why |
| 401 | the key is wrong, or a new one was made. `/soulmcp key renew` |
| 403 | the key rests (`/soulmcp key list`), the emergency stop is on, or a proxy is unknown: the message says which |
| An error about the certificate | [When the agent does not trust it](remote.md#when-the-agent-does-not-trust-it) |
| The agent says that it has no function for something | `/soulmcp test <key> <function>` says who decided that |
| It says that a call was refused, and SoulMCP has nothing in its log | the program has refused it, see [its own question](#the-question-of-the-program-itself) |
| "wait n seconds" | a limit of the key: `/soulmcp key limit`, or `[limits]` in the settings |
| "Only the console of the server can …" | [Locks](#locks) |
