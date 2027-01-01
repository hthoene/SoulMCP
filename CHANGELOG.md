# Changelog

Versions follow [SemVer](https://semver.org); below 1.0 a breaking change raises the middle number.

## 0.5.0 (2027-01-01)

- **Pages of plugins stay readable when the interface for them becomes 1.0:** SoulMCP reads version 0.2 and every 1.x. Until now a plugin on any other version than 0.2 had no pages for agents. `pages.list` still names those on a version it cannot read.

## 0.4.0 (2026-12-31)

- **Needs Soulshale 0.1.0-beta.42 or newer.**
- **Data packs are checked before they count:** `datapacks.write`, `datapacks.switch` and the way back of a changed pack first have the server try the packs, without changing anything. A mistake is named with its pack, file and reason, also one that would show only at the next start. `preview` does the same check.
- **Dimensions, biomes and world generation:** `datapacks.write` also writes `dimension`, `dimension_type`, everything in `worldgen` but structures' files, enchantments and what else the server only reads when it starts. The question and the answer say that it counts from the next start on.
- **A pack that was switched off comes back at its old place** in the order when that is taken back, also if the pack behind it is off by then. `datapacks.switch` takes `after` beside `before`.
- After a change the answer names what the server has left out of other packs, and somebody else's `/reload` at the same moment is no longer taken for the agent's.

## 0.3.0 (2026-12-28)

- **Needs Soulshale 0.1.0-beta.41 or newer.** On beta.40 and older this version does not start.
- **Only what somebody types on the console lifts locks:** a scheduled task, a function of a data pack or another plugin no longer can, nor give the level `full`, `never` or a new secret to a key that has more. The log calls such lines "console, not typed there".
- **Data packs:** `datapacks.write` writes functions, loot tables, recipes, advancements and tags, and `datapacks.switch` switches a pack on or off. For `full`, and only with free commands (`commands.free`); a person is asked each time. The server reads the pack at once, and if it cannot, or dies meanwhile, the old version is back. A function can have only commands of the game that the key may run and nobody has to be asked about.
- `files.write` and `files.move` no longer reach into data packs: `datapacks.write` does, with its checks.
- **Functions between plugins:** with the new setting `functions.interfaces`, off by default, `full` can list and call what plugins offer each other, `plugins.api-list` and `plugins.api-call`. A person reads each call.
- **Tasks of MCP:** in Claude Code from 2.1.304 on work that takes long goes on in the background, and `/tasks` shows how far it is. Other programs get jobs as before.
- **Plugins on and off:** `plugins.enable` and `plugins.disable`, in the levels `operate` and `full`, also for keys that exist already. `plugins.load` loads a new plugin for Paper or Spigot without a restart, in `full` only. A person is asked each time and reads what needs the plugin; `/soulmcp key unlock <key> questions` on the console ends that for one key. No agent can switch SoulMCP itself. To take it away: `/soulmcp key deny <key> plugins.disable`.
- `/soulmcp yes <number> always` no longer counts for `undo.run`, since an undo can do what a person is asked about each time.
- **Commands under the name of the agent:** `command.run` runs a command of the server or a plugin and returns what it says, `command.help` has those a key may run. Each has to be allowed by name, `/soulmcp key allow <key> soulmcp.command.time`; without one a key does not have these functions. The agent is never the console, and the log names it. `op`, `stop`, `whitelist off` and others in `confirm.commands` always ask a person.
- **Free commands are off,** also for `full`. With `commands.free` in the settings a key with the right `soulmcp.command.*` runs any command, each after a question. Read [what that means](docs/guide.md#commands) first.
- `server.lag` measures for some seconds what takes the time of the ticks: worlds, chunks, kinds of entities, blocks and plugins. The levels from `look` on have it, also keys that exist already. While somebody measures on the console, or with `soulshale lag` in `commands.blocked`, it says so.
- **Bans as they happen:** agents that may use `players.bans` can wait for `players.banned`, which tells every ban that is made, changed or lifted, whoever did it.
- **Live lines of the log:** agents that may read the log can wait for `log.warned` and `log.written`. What is private is hidden as in `log.read`.
- **Bans for a time:** `players.ban` takes `minutes`, and `/banlist` names the agent that has banned somebody. A ban that `undo.run` brings back has its end and its date again.
- **Three new functions that no key has before you allow it,** except with `full`: `players.spawn-point` sets where players come back to life, `chat.delete` takes signed messages out of the chat, `backups.list` lists the backups. For example `/soulmcp key allow <key> chat.delete`. A key that may see it in `players.get` also reads the spawn point of a player.
- `game.lookup` finds things by the name players read in English, such as `Block of Quartz`, and `advancements.list` has the titles of the game's own advancements.
- `worlds.find` no longer holds up the ticks and searches as far as `/locate`.
- `server.status` says on request what the memory is used for (`memory-parts`), and the reason of a planned restart. It also knows a restart that was planned before SoulMCP was loaded.
- `backups.create` says why a backup has failed, and `undo.run` puts back how long the empty server waits until it pauses.
- `plugins.list` says of all plugins, also those in Java and WebAssembly, whether they run and why not.

## 0.2.0 (2026-12-27)

- **Look at your keys before you update: those of the level `operate`, also the ones you have already, can then change the pages of all plugins and the plots of SoulPlots as well.** Pages hold the settings of a plugin and what it looks after, such as regions or the items of a shop. To take that away, for each key: `/soulmcp key deny <key> pages.*` and `/soulmcp key deny <key> soulplots.*`. The level `build` gets the functions of SoulEdit; `/soulmcp key deny <key> souledit.*` takes them away.
- **Needs Soulshale 0.1.0-beta.40 or newer.** On beta.39 this version does not start.
- **Still only for test servers.**
- **With SoulEdit, SoulGuard or SoulPlots as WASM, agents need grants to build:** `/wasm grant souledit plugins.call.soulguard` and `/wasm grant souledit plugins.call.soulplots` for SoulEdit, `/wasm grant soulguard services.provide` and `/wasm grant soulplots services.provide` for the other two. Without them SoulEdit refuses what an agent builds and names the grant that is missing. The native builds need none.
- `chat.read` and `log.read` understand lengths of time with several units, such as `1d12h`, and weeks and years, `2w` and `1y`.
- The new setting `messages.default-language` says what players read whose own language has no texts.
- **Fixed: `pages.change` could overwrite what an admin had written into a settings file and not loaded yet.** The value from which the agent begins is now compared with the one in the file, and the refusal names it.
- **Fixed, around what agents may hide and keep:** a question says so if the agent has written more than stands in it, more letters that show nothing are taken out of what it writes, and what a job of its own has answered is no longer passed on once its key may not use the function any more.
- **Fixed: a world deleted on Soulshale 0.1.0-beta.40 could lose its last changes,** and `undo.run` then found parts of it in the old place, if the server was killed at that moment. SoulMCP 0.1.1 has this mistake there. The folder is now moved only once the server has written all of it.
- `events.wait`: an agent waits until something happens and is told at once: a player joins, dies, writes or types a command, ticks get slow, a restart is planned, a backup or a job of its own ends. It hears only what its key could look up, and nothing more as soon as a right is gone. What nobody waits for costs nothing. `events.slow-ms` says from when on ticks are slow.
- Resources: in Claude Code `@soulmcp:soulmcp://server/status`, `players`, `worlds`, `log/latest`, `log/warnings` and `map`.
- Prompts: in Claude Code `/mcp__soulmcp__lag`, `check`, `build` and `player` are ready-made tasks.
- Plugins can add resources, prompts and events of their own.
- MCP's extension for events (`events/list`, `events/poll`), a draft that Claude Code tries out.
- **Agents can use the pages of plugins:** what a plugin offers for SoulPanel, such as regions, the items of a shop or its settings, an agent finds, reads and changes with `pages.list`, `pages.about`, `pages.read`, `pages.options`, `pages.change`, `pages.press` and `pages.saved`. SoulPanel need not be on the server. A change happens only if the values are still those the agent has seen, all of it or nothing, and `undo.run` takes it back. What can give power over the server, by the word of the plugin, asks a person first, with the old and the new value.
- **What the levels get by that:** `operate` sees and changes the pages of all plugins, also with keys that exist already, but sets no passwords there. `full` has all of it. `none`, `look`, `moderate` and `build` get nothing. A key a player has made gets pages only once somebody who has the right for them widens it. New rights: `soulmcp.page.read.<plugin>.<page>`, `soulmcp.page.change.…` and `soulmcp.page.secret.…`. To take them away: `/soulmcp key deny <key> pages.*`.
- **Agents can build,** if [SoulEdit](https://github.com/hthoene/SoulEdit) 0.3.0 or newer is on the server: look at an area, build in steps that one undo takes back, copy, paste, use schematics, and undo or repeat their own builds. What belongs to somebody in SoulGuard or SoulPlots is left out; to change it all the same, a person is asked. The levels `build` and `operate` have the functions of SoulEdit, also for keys that exist already. `/soulmcp key deny <key> souledit.*` takes them away.
- **Agents build for a player** who allows it: `/soulmcp trust <key>` in the game, and `no` behind it to end it. The player's limits, regions, plots and `//undo` hold then, and an operator lends no more than any player has. It ends when they leave. Only the player can give it; they and the console see and end it, and the log names both. Right: `soulmcp.trust`, for operators by default.
- An agent is told to name the player who asked for something, and not to go on under its own rights once that player no longer trusts it.
- **An area for a key:** `/soulmcp key area <key> <world> <corner> <corner>`. The agent changes nothing outside, and undo keeps to it as well.
- **Changed blocks are counted:** 5,000,000 a call and 50,000,000 an hour for each key, with undo and redo (`limits.blocks-a-call`, `limits.blocks-an-hour`, `/soulmcp key limit`). The hour is not kept over a restart. A build with more blocks than before, because SoulEdit's limit was raised, now also needs `blocks-a-call` raised.
- **Regions and plots:** with SoulGuard 0.4.0 and SoulPlots 0.2.0 or newer, `look` and all levels above it see whose a place is; `operate` also claims, changes, joins and clears plots, with a question before anything is lost. This counts for keys that exist already; `/soulmcp key deny <key> soulplots.*` takes it away.
- **The worlds of a key hold for functions of plugins,** too: a function says which of its fields name a world (version 1.2 of the agreement `<plugin>:tools`), and a world the key may not touch does not exist for it.
- `worlds.find` finds the nearest village, stronghold or other structure, or a biome, also where nobody has been, without generating anything.
- `world.view` is a picture at an angle from one of eight sides, or as somebody sees it who stands there. `below` takes the roof off a house.
- `world.search` finds blocks, chests and other blocks that hold something, and texts on signs, in names and books, up to 256 blocks around a place. `world.block` tells everything about one block. What players have written is marked as theirs.
- `world.put-block` puts a single block or a sign with text. `undo.run` brings back what was there, with all it held. Blocks that run commands are refused. While SoulGuard or SoulPlots runs, a person is asked.
- `entities.spawn` and `entities.remove`: a person is asked before something is removed or something is spawned that destroys blocks. Those with a name and tame animals stay unless the agent asks for them, and all can be taken back.
- `scoreboard.read` and `scoreboard.change`: scores, objectives in the sidebar, and teams with color and prefix. A removed objective comes back with all its scores.
- `bossbars.list` and `bossbars.set`: a bar at the top of the screen, for everybody in the game or for some.
- `advancements.list` and `advancements.grant`: what a player has and what is missing, and giving or taking one.
- `entities.get` tells everything about one animal or other entity, and `entities.change` names, moves or heals it, makes it stand still or glow, or changes its size and speed.
- `datapacks.list`: the data packs, whether they are on, and in which order they count.
- Keys with the levels `look`, `moderate`, `build` and `operate` get the new functions by themselves; `/soulmcp key deny` takes one away.

## 0.1.1 (2026-12-26)

One correction, and nothing else. Updating is recommended to everybody who has more than one key.

- **Fixed: `log.read` showed what other agents had given to a function.** A question to a person stands on the console with all of it, and so in the log of the server, where every key from the level `look` on could read it, such as the new balance of a player. Without `soulmcp.see.private` a key now reads only who asked and for which function. The same holds for `/soulmcp details`, answers to commands and `log.also-console`. People see all of it as before.
- **To update,** put the new file in place of the old one and start the server again. Keys and settings stay as they are, and lines 0.1.0 has already written are hidden, too.

## 0.1.0 (2026-12-25)

The first version, for Soulshale 0.1.0-beta.39 or newer: AI agents such as Claude Code and Codex look after a server, within the limits its owner sets. [Installation and first steps](README.md), [guide](docs/guide.md), [reference](docs/reference.md).

- **For test servers.** An agent can change and delete worlds. Try it on a server that does not matter to you, or on a copy.
- **Native only.** WASM plugins cannot listen on a port, so there is no `soulmcp.wasm`.
- **Mostly tried on Linux.** The package holds builds for Windows and macOS, too, but those have hardly been tried yet. [Tell us](https://github.com/hthoene/SoulMCP/issues) how it went.
- **Not there yet:** running any command, and switching plugins on, off or to a new version without a restart. Both wait for Soulshale.

### What is in it

- Agents connect at `http://127.0.0.1:25590/mcp` as soon as a key exists, with MCP 2026-07-28 or the versions back to 2025-03-26. Whoever loses a right loses the function at once, without connecting anew.
- One address, one key or a wrong key beside the right one cannot cut off the others: each has a share of the connections, a right key opens even where wrong ones were tried, and requests that call nothing have a limit (`limits.requests-a-minute`). Whoever shows no key gives way to a new connection (`listen.strangers`). A proxy on the same machine that SoulMCP does not know is refused, with a message that says what to enter in `trusted-proxies`.
- The port can be encrypted (TLS 1.3 and 1.2) with a certificate of yours: `listen.tls.certificate` and `listen.tls.key`. A renewed one is used without a restart, and a broken one never replaces a good one. [Connecting from another machine](docs/remote.md) has this and the simpler ways.
- Nobody is asked about a call that cannot work: it is refused at once. The question, and the answer the agent gets while it waits, say what exactly would happen.
- What takes longer than 5 seconds goes on as a job: the agent gets its number, what it does and how far it is. `jobs.list` shows them, `jobs.wait` waits for the end, `jobs.cancel` stops one or takes back a question to a person. After a crash the agent is told what was cut off. Work of other plugins that goes on after their answer is in the same list (version 1.1 of the agreement `<plugin>:tools`).
- Each key can have limits of its own for jobs at the same time and for waiting questions (`/soulmcp key limit`), and `limits.tick-ms` says how much of a tick agents may take.
- What is dangerous waits for a person: `/soulmcp yes`, `no` and `details`, with buttons in the game. The agent is told how long the question stays open.
- `/soulmcp key ask-program <key> on`, on the console, also shows the questions of a key in the program of its agent, such as Claude Code or Codex, beside the game and the console. The first answer counts, and the log says where it came from. Off by default.
- The owner can lift every lock for a single key, on the console: `/soulmcp key unlock <key> questions`, `secrets`, `private`, `limits` and others, or `all`. `/soulmcp key lock` puts them back, `/soulmcp key rights` shows what is lifted, and so does each line of the log. Nothing changes for keys nobody touches.
- `/soulmcp key create <name> <level> <client> unlocked` lifts all of them from the start, for a server on which the agent may do everything.
- Lifting locks, the level `full` and a new secret for a key that has either are refused over RCON and the control socket: only the console itself does that. The log tells such lines from those typed on the console.
- A [guide for operators](docs/guide.md): setting up, connecting Claude Code and Codex, rights, questions, locks, and what an agent sees.
- `/soulmcp stop` cuts off all agents, also after a restart, until `/soulmcp start`; so does a file named `STOP` in the folder of the plugin.
- Every call is a line in `plugins/soulmcp/log/`. A key with very much to say gets short lines for the rest of the day (`log.key-mb-a-day`), so that it does not push out the others.
- What agents have done can be taken back: `undo.list` and `undo.run` for the agent, `/soulmcp undo` for people. `[undo]` in the settings says how long and how much is kept.
- Files of the server: `files.list`, `files.read`, `files.search`, `files.write`, `files.move` and `files.delete`, for the level `full`. Secrets stand there as `<hidden>` and survive when something beside them is changed. What was there is kept for `undo.run`, a crash never leaves half a file, and no path leads out of the server's folder by `..` or a link. `files.roots` opens other folders, `limits.files-mb-a-day` says how much a key writes.
- Settings of the server: `config.read` finds one with its explanation, `config.set` changes it in its file, from the next start on.
- Plugins: `plugins.list` shows all with version and state, and what the log says of one that failed. `plugins.install` puts one in from a site in `plugins.sites` or a file on the server, from the next restart on, and keeps the version before.
- Four more locks: `own-folder`, `outside`, `loaded-worlds` and `server-settings`. Whoever may write files or install plugins can in effect do everything on the server; the [guide](docs/guide.md#files-and-plugins) says what follows from that.
- `worlds.load` loads and unloads worlds. `worlds.delete` deletes one after a person has agreed, and keeps it for `undo.run`.
- `worlds.set` changes time, weather, border, spawn, difficulty and game rules of a world, and `undo.run` puts the old values back.
- Functions that look at the server: `server.status`, `server.crowded`, `players.list`, `worlds.list`, `worlds.get`, and `world.map`, a picture of the world from above. They take at most 2 ms of a tick on average, and answer while an empty server pauses, too.
- `backups.create` makes a backup of the worlds, as a job if it takes long, and says what is not in it: plugins and settings. A person is asked if the server would delete an old one for it that this key has not made, and each key makes at most one in 10 minutes (`limits.backup-minutes`).
- Players: `players.get` and `players.find` tell about everybody who has been here, `players.message` writes in the chat, as a title or above the hotbar. `players.kick`, `ban`, `unban`, `bans`, `whitelist` and `teleport` do what their names say, say when nothing had to be done, and all but a kick can be taken back. More players at once than `confirm.players` need a yes.
- `chat.read` reads what players have said, `chat.say` says something in the name of the agent. The chat is only kept while a key may read it (`private.chat-lines`), private messages only with `soulmcp.see.private`.
- `log.read` reads the log of the server from its end, by level, time, plugin or text. Passwords, addresses and private messages are hidden, repeated lines are counted. Of commands that may carry a message only the name is shown (`private.shown-commands` and `private.login-commands` say more of your plugins), the chat needs the right for `chat.read`, and without `soulmcp.see.private` only the day stands with who came and went.
- `server.restart` restarts the server after a countdown, once a person has agreed, or calls that off; afterwards `server.status` says that it worked. `server.set` changes message of the day, player limit, view distance, spawn protection and the pause of an empty server until the next restart, and can be taken back.
- `server.status` says which memory it means, and takes the figures from one place.
- `world.blocks` counts the blocks of a box or gives them as layers of text, `world.heights` finds the ground, water and flat places to build on, `entities.list` lists animals, monsters and items by kind, area and name. Names people have given are marked as foreign text.
- `game.lookup` tells how something is crafted, which enchantments fit on an item, and the properties and tags of blocks, items, entities, biomes and enchantments of this version, data packs included.
- Thousands of functions: from 500 on (`functions.short-from`) every agent gets the short list and searches for the others, also Claude Code. `find_functions` answers within a millisecond among 2,000, finds more, and shows functions of several plugins if they do the same.
- `/soulmcp log [key]` shows the last calls.
- Messages follow the common design of our plugins; `[messages]` and `[colors]` in the settings change it.
- Keys for agents with levels, rights, worlds and limits, kept as hashes in `plugins/soulmcp/keys.toml`.
- Other plugins offer functions to agents with the agreement `<plugin>:tools`; SoulMCP finds them whichever starts first and is loaded anew. `functions.new` and `/soulmcp allow-plugin` say whether they count. `examples/shop` is such a plugin, native, as WASM and in Java.
- `/soulmcp`: keys, rights and why a key may use a function or not.
