<!-- Written from the code by a test, see its end for how. Do not edit. -->

# Reference

Every command, permission and setting of SoulMCP. How they work together is in the
[specification](specification.md).

`<name>` has to be typed, `[name]` can be left out. Switches such as `-p` can stand anywhere.

## SoulMCP itself

### `/soulmcp allow-plugin <plugin> [answer]`

Lets agents have the functions a plugin offers, as far as their keys allow them, or not.

- `plugin` – the id of a plugin
- `answer` – one of: yes, no
- Permission: `soulmcp.functions.change`

### `/soulmcp functions [group] [-p <page>]`

Lists the functions agents can have, ours and those of other plugins, with what each can do.

- `group` – a text; put it in quotes if it contains spaces
- `-p` – Another page (a whole number from 1 to 100000)
- Permission: `soulmcp.functions`

### `/soulmcp log [key] [-p <page>]`

Shows what agents have done, the newest first. The files in plugins/soulmcp/log tell more.

- `key` – the name of a key
- `-p` – Another page (a whole number from 1 to 100000)
- Permission: `soulmcp.log`

### `/soulmcp reload`

Reads settings, keys and texts again.

- Permission: `soulmcp.reload`

### `/soulmcp start`

Ends the emergency stop: agents can connect again.

- Permission: `soulmcp.start`

### `/soulmcp status`

Shows whether agents can connect, who was here within the last hour and which questions wait.

- Permission: `soulmcp.status`

### `/soulmcp stop`

Emergency stop: cuts off all agents at once and ends their work. What has happened stays.

- Permission: `soulmcp.stop`

### `/soulmcp test <key> <function>`

Says whether a key may use a function, and what decides that.

- `key` – the name of a key
- `function` – the name of a function, such as players.list
- Permission: `soulmcp.key.rights`

### `/soulmcp trust [key] [answer]`

Lets an agent build on your behalf while you are in the game, or ends that with no. Without a key it lists who trusts whom.

- `key` – the name of a key
- `answer` – a text; put it in quotes if it contains spaces
- Permission: `soulmcp.trust`

### `/soulmcp undo [number] [-p <page>]`

Lists what agents have done and can be taken back, or takes one of it back by its number.

- `number` – a whole number from 1 to 4294967295
- `-p` – Another page (a whole number from 1 to 100000)
- Permission: `soulmcp.undo`

### `/soulmcp version`

Shows the versions of SoulMCP and of the server.

- Permission: `soulmcp.version`

## Keys

### `/soulmcp key allow <key> <right>`

Allows a key more: a function, a group such as players.\*, or a right such as soulmcp.see.private.

- `key` – the name of a key
- `right` – a function, a group such as players.\*, or a right such as soulmcp.see.private
- Permission: `soulmcp.key.allow`

### `/soulmcp key area <key> <world> [from] [to]`

Lets an agent build only in one part of a world, between two corners such as 0,60,0 and 200,120,200, or everywhere again with off.

- `key` – the name of a key
- `world` – a loaded world, or off
- `from` – coordinates x,y,z; ~ counts from your position
- `to` – coordinates x,y,z; ~ counts from your position
- Permission: `soulmcp.key.area`

### `/soulmcp key ask-program <key> <on>`

Also asks whoever sits at the program of an agent, beside the game and the console. Only the console can switch it on.

- `key` – the name of a key
- `on` – one of: on, off
- Permission: `soulmcp.key.ask-program`

### `/soulmcp key confirm <key> <questions>`

Chooses when an agent has to wait for a person to agree. Only the console can choose never.

- `key` – the name of a key
- `questions` – one of: danger, all, after-foreign-text, never
- Permission: `soulmcp.key.confirm`

### `/soulmcp key create <name> <level> [client] [unlocked]`

Makes a key for an agent and shows what its program needs. With unlocked behind it, all locks are lifted from the start, as key unlock does; only the console can do that.

- `name` – a text; put it in quotes if it contains spaces
- `level` – a level: none, look, moderate, build, operate, full or one of the settings
- `client` – one of: claude, codex, other
- `unlocked` – one of: unlocked
- Permission: `soulmcp.key.create`

### `/soulmcp key deny <key> <right>`

Denies a key a function, a group or a right, whatever its level says.

- `key` – the name of a key
- `right` – a function, a group such as players.\*, or a right such as soulmcp.see.private
- Permission: `soulmcp.key.deny`

### `/soulmcp key level <key> <level>`

Gives a key another level. What it is allowed or denied besides stays.

- `key` – the name of a key
- `level` – a level: none, look, moderate, build, operate, full or one of the settings
- Permission: `soulmcp.key.level`

### `/soulmcp key limit <key> <what> <most>`

Gives a key a limit of its own; 0 means none. If its limits were lifted, all of them count again.

- `key` – the name of a key
- `what` – one of: calls-a-minute, calls-at-once, jobs-at-once, pictures-a-minute, questions, questions-a-minute, log-mb-a-day, files-mb-a-day, blocks-a-call, blocks-an-hour
- `most` – a whole number from 0 to 4000000000
- Permission: `soulmcp.key.limit`

### `/soulmcp key list [-p <page>]`

Lists all keys with their levels.

- `-p` – Another page (a whole number from 1 to 100000)
- Permission: `soulmcp.key.list`

### `/soulmcp key lock <key> <lock>`

Puts locks of a key back in force, one or all.

- `key` – the name of a key
- `lock` – a lock: questions, secrets, private, limits, own-folder, outside, loaded-worlds, server-settings, or all
- Permission: `soulmcp.key.lock`

### `/soulmcp key pause <key>`

Lets a key rest: the agent gets nothing until /soulmcp key resume.

- `key` – the name of a key
- Permission: `soulmcp.key.pause`

### `/soulmcp key remove <key>`

Removes a key for good.

- `key` – the name of a key
- Permission: `soulmcp.key.remove`

### `/soulmcp key renew <key> [client] [-k]`

Gives a key a new secret. The old one no longer works.

- `key` – the name of a key
- `client` – one of: claude, codex, other
- `-k` – The old one works for another hour
- Permission: `soulmcp.key.renew`

### `/soulmcp key reset <key> <right>`

Forgets what a key was allowed or denied besides, so that its level decides again.

- `key` – the name of a key
- `right` – a function, a group such as players.\*, or a right such as soulmcp.see.private
- Permission: `soulmcp.key.reset`

### `/soulmcp key resume <key>`

Lets a paused key go on.

- `key` – the name of a key
- Permission: `soulmcp.key.resume`

### `/soulmcp key rights <key>`

Shows what a key may do.

- `key` – the name of a key
- Permission: `soulmcp.key.rights`

### `/soulmcp key unlock <key> <lock>`

Lifts locks of a key, one or all, and says what that means. Only the console can.

- `key` – the name of a key
- `lock` – a lock: questions, secrets, private, limits, own-folder, outside, loaded-worlds, server-settings, or all
- Permission: `soulmcp.key.unlock`

### `/soulmcp key view <key> <list>`

Chooses whether an agent gets the whole list of its functions or searches in it.

- `key` – the name of a key
- `list` – one of: auto, short, all
- Permission: `soulmcp.key.view`

## Functions for agents

What agents can call, and the levels a key can begin with. `soulmcp key allow` and `deny` change it
for a single key. Functions of other plugins are not here: `/soulmcp functions` lists them.
`command.run` and `command.help` are there only for a key that may run a command:
`soulmcp key allow <key> soulmcp.command.<name>`.

| Function | Class | What it does | none | look | moderate | build | operate | full |
|---|---|---|---|---|---|---|---|---|
| `advancements.grant` | change | Gives a player an advancement or takes it away. As in the game everybody may read of it in the chat, and the player gets what it gives. undo.run restores the progress from before. |  |  | yes |  | yes | yes |
| `advancements.list` | read | Advancements: which ones a player has made, and which are missing. |  | yes | yes | yes | yes | yes |
| `backups.create` | change | Makes a backup, a safety copy of all loaded worlds, now, while the server goes on: buildings, chests and inventories. Plugins, their data and settings are not in it. The server keeps only the newest ones: a person has to agree if an old one goes that you have not made. |  |  |  |  | yes | yes |
| `backups.list` | read | The backups of the server: when each safety copy was made, how large it is, and whether you have made it. |  |  |  |  |  | yes |
| `bossbars.list` | read | The boss bars at the top of the screen that commands, plugins or you have made, and the players that see them. Those of a wither or a dragon are not among them. |  | yes | yes | yes | yes | yes |
| `bossbars.set` | change | Shows a boss bar at the top of the screen, such as the progress of an event or a countdown, changes it or takes it away. undo.run makes it what it was. |  |  |  |  | yes | yes |
| `chat.delete` | change | Takes messages of players out of the chat, such as insults or spam: nobody sees them any more. They stay in the log. It cannot be undone. |  |  |  |  |  | yes |
| `chat.read` | read | What players have said in the chat, the newest last: the recent messages, those of one player, or what is new since your last look. Private messages are left out unless your key may see them. |  |  | yes |  | yes | yes |
| `chat.say` | change | Says something in the chat to all players. They see your name and that you are an AI agent. players.message writes to single players, or shows a title. |  |  | yes |  | yes | yes |
| `command.help` | read | The commands of the server and its plugins that your key may run with command.run, and how one of them is written. |  |  |  |  | yes | yes |
| `command.run` | change | Runs a command of the server or a plugin as you, under the name of your key, and returns what it said. Prefer a function made for the purpose: it checks more and can be taken back. Your key needs a right for each command, and selectors such as @a need free commands. command.help has the commands you may run. |  |  |  |  | yes | yes |
| `config.read` | read | What a setting of the server does and what it is set to, or all settings with a word: soulshale.toml and server.properties. What was changed since the start counts only from the next one on. |  |  |  |  | yes | yes |
| `config.set` | danger | Changes a setting in the file of the server, which counts from its next start on. What counts at once, such as the view distance, server.set changes. The old file is kept for undo.run. A person has to agree. |  |  |  |  | yes | yes |
| `datapacks.list` | read | The data packs of the server, whether each is on, and in which order they count. |  | yes | yes | yes | yes | yes |
| `entities.change` | change | Gives one animal, monster or armor stand a name, moves it, heals it, makes it stand still, glow or live for ever, or sets attributes such as size and speed. |  |  |  | yes | yes | yes |
| `entities.get` | read | Everything about one animal, such as a wolf or a villager: who owns it, its health, effects and attributes, what it wears and carries. entities.list finds its id. |  | yes | yes | yes | yes | yes |
| `entities.list` | read | Entities such as animals, monsters, dropped items and armor stands: how many of each kind, and where they are. By kind, area or name. Only in loaded chunks; players are in players.list. |  | yes | yes | yes | yes | yes |
| `entities.remove` | danger | Removes, clears or kills dropped items, animals or monsters, by kind or by their ids. Those with a name and tame ones stay unless you ask for them. undo.run brings them back. |  |  |  | yes | yes | yes |
| `entities.spawn` | change | Spawns animals, monsters, armor stands and the like. undo.run removes them again. A person has to agree to those that destroy blocks. |  |  |  | yes | yes | yes |
| `events.wait` | read | Waits until something happens, such as a player joining, a message in the chat, slow ticks or the end of a job of yours, and tells it. Call it without kinds for the list of them. Go on with after, so that you miss nothing between two calls. | yes | yes | yes | yes | yes | yes |
| `files.delete` | danger | Deletes a file, or a folder with everything in it. It is kept for a while, so that undo.run brings it back. The folder of a world is for worlds.delete. A person has to agree. |  |  |  |  |  | yes |
| `files.list` | read | What is in a folder: files and folders with size and time. For the state of plugins ask plugins.list. |  |  |  |  |  | yes |
| `files.move` | danger | Moves or renames a file or folder. Nothing is written over. undo.run moves it back. A person has to agree. |  |  |  |  |  | yes |
| `files.read` | read | Reads a text file, a long one in parts. Passwords, tokens and addresses of players stand there as <hidden> unless your key sees them. config.read has the settings with their explanation, log.read the log. |  |  |  |  |  | yes |
| `files.search` | read | Finds a text in all files, such as a setting whose file you do not know. Only in text files, and not in what is hidden from your key. |  |  |  |  |  | yes |
| `files.write` | danger | Writes a text file: a new one, a whole one, or another text for one passage. The old version is kept for undo.run. <hidden> stands for a secret you do not see: leave its line as it is, and the secret stays. Most plugins read a file only after a restart. Not for programs, which plugins.install puts in, nor for loaded worlds. A person has to agree. |  |  |  |  |  | yes |
| `game.lookup` | read | Looks something up in this version of the game: how to craft an item, which enchantments fit on it, ids, English names and properties of blocks, items, entities, biomes and enchantments. Also what data packs have added. |  | yes | yes | yes | yes | yes |
| `jobs.cancel` | change | Cancels a job of yours: stops work that still runs after the step it is in, or takes back a call that waits for a person. What has happened by then stays. | yes | yes | yes | yes | yes | yes |
| `jobs.list` | read | Your jobs: what still runs, such as a backup, and how far it is, what waits for a person, and what has ended within the last hour. jobs.wait has the results. | yes | yes | yes | yes | yes | yes |
| `jobs.wait` | read | Waits until a job of yours has ended, and answers what came of it, or how far it is. Call it again while the job still runs. What a person has to answer can take minutes: the result is kept for an hour, so you need not wait for it without a break. | yes | yes | yes | yes | yes | yes |
| `log.read` | read | What the server and its plugins have written into the log today, the newest first: errors, warnings, commands. For what is wrong ask for the level warning. The same line many times is told once with its number. Passwords, addresses and what may be private are hidden unless your key sees them. Who came and went stands at the end of the first page then, without since and until. The chat is in it only if your key may read it. |  | yes | yes | yes | yes | yes |
| `me` | read | What your key may do here, and what a person has to agree to first. In limits 0 means no limit. | yes | yes | yes | yes | yes | yes |
| `pages.about` | read | What a page of a plugin is made of: each value with its path, what it may be and when it counts, and the buttons. Read it before you change something there. What the values are now, pages.read tells. |  |  |  |  | yes | yes |
| `pages.change` | change | Changes settings and contents on the pages of a plugin: other values (set), entries of lists such as members (add, take), a new object (make) or none any more (remove). Name each value as you have seen it in from: if somebody has changed it meanwhile, nothing happens and you are told. Put changes that belong together into one call. A person is asked first about what can give power over the server. |  |  |  |  | yes | yes |
| `pages.list` | read | The pages for settings and contents besides those of the game: protected regions, items and prices of a shop, limits, messages. Begin here to look at or change something like that, then pages.about. |  |  |  |  | yes | yes |
| `pages.options` | read | What a plugin proposes for a value on one of its pages. For values that have options in pages.about. |  |  |  |  | yes | yes |
| `pages.press` | change | Presses a button on a page of a plugin, such as one that resets something or sends a test message. It cannot be taken back, so a person is asked first unless the plugin says it is harmless. |  |  |  |  | yes | yes |
| `pages.read` | read | What the values on a page of a plugin are now: settings, or the objects there, such as regions, warps or the items of a shop. Finds objects by a text (search), by values (where) and in an order (sort). Each value has the path that pages.change wants. |  |  |  |  | yes | yes |
| `pages.saved` | read | Whether what you have changed on a page of a plugin is on the disk by now. Only for an answer that says it is not. |  |  |  |  | yes | yes |
| `players.ban` | change | Bans players, such as griefers, or addresses: they are sent away and cannot come back until the time is over or players.unban. A person has to agree if it is many players, an operator or an address. |  |  | yes |  | yes | yes |
| `players.bans` | read | Who is banned, players and addresses: since when, by whom and why. Addresses are numbers unless your key sees private data. |  | yes | yes | yes | yes | yes |
| `players.find` | read | Finds players who have been here by a part of their name, whether they are online or not. players.get tells more of one. |  | yes | yes | yes | yes | yes |
| `players.get` | read | Everything about one player, also if they are offline: when they were first and last seen, how long they have played, where they are, health, statistics such as deaths, and whether they are banned, on the whitelist or an operator. |  | yes | yes | yes | yes | yes |
| `players.kick` | change | Kicks players out of the game: they are sent away with a reason and can join again at once. players.ban keeps them out. A person has to agree if it is many. |  |  | yes |  | yes | yes |
| `players.list` | read | Who is online: world, position, mode, health and how fast their connection is. |  | yes | yes | yes | yes | yes |
| `players.message` | change | Sends a message to one player, several or everybody in the game: in the chat, as a title, or as a line above the hotbar (action bar). In the chat they see that it comes from you, an AI agent. |  |  | yes |  | yes | yes |
| `players.spawn-point` | change | Sets where players respawn after a death, or takes that away. players.get says where it is. A bed they sleep in later sets it anew. |  |  |  |  |  | yes |
| `players.teleport` | change | Teleports players to another player, to a position, or to the spawn of a world. undo.run brings them back. A person has to agree if it is many. |  |  | yes |  | yes | yes |
| `players.unban` | change | Lifts the ban of players or addresses (pardon): they can join again. Says who was not banned at all. |  |  | yes |  | yes | yes |
| `players.whitelist` | change | The whitelist, the list of players who are allowed to join: says who is on it and whether it is on, adds players and removes them, and switches it on or off. |  |  | yes |  | yes | yes |
| `plugins.disable` | danger | Switches a plugin off at once and for good, until plugins.enable. What it protects is open then. Plugins in Java that need it go off with it. Not for SoulMCP. A person has to agree. |  |  |  |  | yes | yes |
| `plugins.enable` | danger | Switches a plugin on that is off, has failed or has crashed, without a restart if it can do that. A person has to agree. |  |  |  |  | yes | yes |
| `plugins.install` | danger | Puts in a plugin or a new version of one: from an address on a site the owner has allowed, or from a file that is on the server already. It is checked first, and counts from the next restart on: server.restart. The version before is kept for undo.run. A person has to agree. |  |  |  |  |  | yes |
| `plugins.list` | read | All plugins with version, kind and state, and why one has failed. log.read may tell more. |  | yes | yes | yes | yes | yes |
| `plugins.load` | danger | Loads a new plugin for Paper or Spigot whose .jar is in the folder plugins already, such as after plugins.install, without a restart. All others, and new versions of plugins that run, count from the next restart on. A person has to agree. |  |  |  |  |  | yes |
| `scoreboard.change` | change | Gives scores, makes objectives and shows them in the sidebar of the scoreboard, makes teams with a color and a prefix, and puts players into them. |  |  |  |  | yes | yes |
| `scoreboard.read` | read | The scoreboard: its objectives and teams, the scores of an objective with the highest first, those of one player, or who is in a team. |  | yes | yes | yes | yes | yes |
| `server.crowded` | read | The loaded chunks with the most entities and blocks with data, such as hoppers, and what they are. If players say that it lags or stutters, farms and heaps of items that slow the server down show up here. |  | yes | yes | yes | yes | yes |
| `server.lag` | read | Why the server lags, stutters or freezes: measures for some seconds and says what takes the time of the ticks: worlds, chunks with their place, kinds of entities, blocks and plugins. Measure while it is slow. |  | yes | yes | yes | yes | yes |
| `server.restart` | danger | Restarts the server after a countdown that players see, or calls a planned restart off with cancel. The connection breaks then; when the server is back, last-restart in server.status says that it worked. What server.set has changed is as before after it. |  |  |  |  | yes | yes |
| `server.set` | change | Changes settings of the server: message of the day, player limit, view distance, protected spawn, when it pauses while empty. It counts at once and until the next restart. A shorter view distance takes work off a slow server. A person has to agree if nobody else could join. |  |  |  |  | yes | yes |
| `server.status` | read | How the server is doing: whether it keeps up, what takes its memory (RAM), processor, players and worlds. Start here when something is slow; server.crowded says where many entities are. |  | yes | yes | yes | yes | yes |
| `undo.list` | read | What you have done here and can take back, the newest first. undo.run does it. Plugins that build have an undo of their own. |  |  | yes | yes | yes | yes |
| `undo.run` | change | Takes back something you have done, such as a deleted world or a changed game rule, by its number. What others have changed since then in the same place is lost. |  |  | yes | yes | yes | yes |
| `world.block` | read | One block in full: its properties, the text of a sign, the items in a chest, the book on a lectern, its biome. world.blocks tells many. |  | yes | yes | yes | yes | yes |
| `world.blocks` | read | The blocks of a box: how many of each kind, or each block layer by layer. world.map shows a place faster, world.heights finds one to build. |  | yes | yes | yes | yes | yes |
| `world.heights` | read | The height of the ground in an area as a grid, with slope and water, and its flattest places: where can one build a house? |  | yes | yes | yes | yes | yes |
| `world.map` | read | A picture of an area from above, north at the top, with coordinates and players. Look here before you choose a place, and again after you have built. Darker water is deeper; brighter ground rises to the south. |  | yes | yes | yes | yes | yes |
| `world.put-block` | change | Puts a single block at a position, such as a chest or a sign with text, or air. undo.run brings back what it was. |  |  |  | yes | yes | yes |
| `world.search` | read | Finds what stands nearest: a kind of block, containers and others that hold something, or a text on a sign, in a name or a book. Also far from all players. worlds.find finds villages and biomes, entities.list animals. |  | yes | yes | yes | yes | yes |
| `world.view` | read | A picture of a house or whatever else you have made, at an angle or through the eyes of a player in front of it. In the colours of maps, without textures, wild grass, animals and players. |  | yes | yes | yes | yes | yes |
| `worlds.delete` | danger | Deletes a world with everything in it. Players go to the main world. Its folder is kept for a while, so that undo.run brings it back whole. The main world with its nether and end cannot be deleted. A person has to agree. |  |  |  |  | yes | yes |
| `worlds.find` | read | Where the nearest structure is, such as a village, stronghold or temple, or the nearest biome. Also in terrain nobody has been to, without generating it. world.search finds blocks, chests and signs. |  | yes | yes | yes | yes | yes |
| `worlds.get` | read | Everything about one world: size, spawn, border, time, weather, difficulty and game rules. |  | yes | yes | yes | yes | yes |
| `worlds.list` | read | The worlds of the server, with players and chunks. worlds.get tells more of one that is loaded. |  | yes | yes | yes | yes | yes |
| `worlds.load` | change | Loads a world that is on the disk, or saves and unloads one: `loaded: false`. Players in it go to the main world. Nothing of the world is lost, and after a restart the server loads the worlds it loads by itself. |  |  |  |  | yes | yes |
| `worlds.set` | change | Changes one world: time, such as day or night, weather, border, spawn, difficulty and game rules, one or several at once. Others may share what is changed; the answer names it. |  |  |  | yes | yes | yes |

## Resources, prompts and events

They have no right of their own: a key has each with the functions it needs. Whoever has
`events.wait` hears of the events of its functions. Those of other plugins come on top.

| Resource | What it holds | Needs |
|---|---|---|
| `soulmcp://server/status` | Whether the server keeps up, its memory, processor, players and worlds. | `server.status` |
| `soulmcp://players` | Who is in the game. | `players.list` |
| `soulmcp://worlds` | The worlds of the server. | `worlds.list` |
| `soulmcp://log/latest` | The last lines of the log. Players write parts of it. | `log.read` |
| `soulmcp://log/warnings` | The last warnings and errors of the log. | `log.read` |
| `soulmcp://map` | A picture of the main world from above, around its spawn point. | `world.map` |

| Prompt | What it does | Fields | Needs |
|---|---|---|---|
| `lag` | Finds out why the server stutters, and changes nothing. | `where` | `server.status` |
| `check` | Looks through the server for what needs care, and changes nothing. |  | `server.status` |
| `build` | Builds something in a world. | `what`, `where` | `world.put-block`, `world.heights` |
| `player` | Tells what is known of a player and what they did. | `name`, `about` | `players.get` |

| Event | When | Needs |
|---|---|---|
| `players.joined` | A player joins, also for the first time. | `players.list` |
| `players.left` | A player leaves. | `players.list` |
| `players.died` | A player dies. | `players.list` |
| `players.advanced` | A player gets an advancement. | `advancements.list` |
| `players.banned` | A player or an address is banned, or a ban is changed or lifted. A ban that runs out is not told. | `players.bans` |
| `players.commanded` | A player types a command. | `log.read` |
| `chat.said` | A player writes in the chat. | `chat.read` |
| `log.warned` | The server or a plugin writes a warning or an error into the log. | `log.read` |
| `log.written` | The server or a plugin writes anything into the log, warnings and errors too. The chat is not in it. | `log.read` |
| `server.slow` | Ticks get slow, stay slow for another minute, or are all right again. | `server.status` |
| `server.restart` | A restart is planned or called off. | `server.status` |
| `server.backup` | A backup has ended, well or not. | `server.status` |
| `jobs.changed` | A job of yours goes on after a yes, waits for a person or has ended. | `jobs.wait` |

## Permissions

Operators have all of them, nobody else has any. What a key may do is no permission of a player, but
has names of the same kind: `soulmcp.fn.players.list` for a function. A player can give a key only
those they have themself.

| Permission | Default | Allows |
|---|---|---|
| `soulmcp.confirm` | operators | `/soulmcp details`, `/soulmcp no`, `/soulmcp yes` |
| `soulmcp.files.<name>` | operators | Giving a key this folder of `files.roots` in the settings. |
| `soulmcp.fn.<function>` | operators | Giving a key this function, such as `soulmcp.fn.players.list`. |
| `soulmcp.functions` | operators | `/soulmcp functions` |
| `soulmcp.functions.change` | operators | `/soulmcp allow-plugin` |
| `soulmcp.key.allow` | operators | `/soulmcp key allow` |
| `soulmcp.key.area` | operators | `/soulmcp key area` |
| `soulmcp.key.ask-program` | operators | `/soulmcp key ask-program` |
| `soulmcp.key.confirm` | operators | `/soulmcp key confirm` |
| `soulmcp.key.create` | operators | `/soulmcp key create` |
| `soulmcp.key.deny` | operators | `/soulmcp key deny` |
| `soulmcp.key.level` | operators | `/soulmcp key level` |
| `soulmcp.key.limit` | operators | `/soulmcp key limit` |
| `soulmcp.key.list` | operators | `/soulmcp key list` |
| `soulmcp.key.lock` | operators | `/soulmcp key lock` |
| `soulmcp.key.pause` | operators | `/soulmcp key pause` |
| `soulmcp.key.remove` | operators | `/soulmcp key remove` |
| `soulmcp.key.renew` | operators | `/soulmcp key renew` |
| `soulmcp.key.reset` | operators | `/soulmcp key reset` |
| `soulmcp.key.resume` | operators | `/soulmcp key resume` |
| `soulmcp.key.rights` | operators | `/soulmcp test`, `/soulmcp key rights` |
| `soulmcp.key.unlock` | operators | `/soulmcp key unlock` |
| `soulmcp.key.view` | operators | `/soulmcp key view` |
| `soulmcp.log` | operators | `/soulmcp log` |
| `soulmcp.page.<read\|change\|secret>.<plugin>.<page>` | operators | Giving a key this page of a plugin: to see it, to change it, or to set a password there. |
| `soulmcp.reload` | operators | `/soulmcp reload` |
| `soulmcp.see.private` | operators | Giving a key the right to see addresses of players, private messages, and when exactly somebody was here. |
| `soulmcp.start` | operators | `/soulmcp start` |
| `soulmcp.status` | operators | `/soulmcp status` |
| `soulmcp.stop` | operators | `/soulmcp stop` |
| `soulmcp.trust` | operators | `/soulmcp trust` |
| `soulmcp.undo` | operators | `/soulmcp undo` |
| `soulmcp.version` | operators | `/soulmcp version` |
| `soulmcp.world.<world>` | operators | Giving a key what belongs to this world. |

## Settings

They are in `plugins/soulmcp/config.toml`; `/soulmcp reload` reads them again.

### `[listen]`

Where SoulMCP listens. Without a key it does not listen at all.

| Setting | Default | What it does |
|---|---|---|
| `address` | `"127.0.0.1"` | The address. Only programs on this machine reach 127.0.0.1. From another machine an SSH tunnel is the simplest way: ssh -L 25590:127.0.0.1:25590 you@server In a container it has to be 0.0.0.0, with allow-plain or a certificate, and -p 127.0.0.1:25590:25590. |
| `port` | `25590` | The port. Not that of the game. |
| `allow-plain` | `false` | Whether to listen on an address other machines reach although nothing is encrypted then: whoever is on the way can read the keys. Right behind a proxy that encrypts, in a private network such as WireGuard, and in a container. With a certificate in listen.tls it is not needed. |
| `origins` | `[]` | Web pages that may call SoulMCP, such as "https://example.com". All others are refused. |
| `trusted-proxies` | `[]` | Addresses of proxies in front of SoulMCP, ["127.0.0.1"] for one on this machine. Only from them the header X-Forwarded-For says who an agent is, and they have to send it. |
| `connections` | `32` | Connections at the same time. One of eight is kept for addresses from which an agent has come in before, and one key never takes more than three of four. |
| `strangers` | `8` | Connections from one address (IPv6: a /64) that have not shown a key yet; from a /56 twice as many. One more cuts the oldest of them, as it does when no place is left at all: an agent shows its key at once. This machine and trusted-proxies stand for many and have only the limit of all places. |

### `[listen.tls]`

The connection is encrypted with a certificate of yours, for agents on other machines. Both are files in PEM, by their full path or from the folder of this file, and are read again when they change. Empty: nothing is encrypted. docs/remote.md in the repository has the other ways, which are often simpler.

| Setting | Default | What it does |
|---|---|---|
| `certificate` | `""` | The certificate, followed by its chain, such as fullchain.pem of certbot. The programs of the agents have to trust it, and have to connect to a name that is in it. |
| `key` | `""` | The private key without a password, such as privkey.pem of certbot. The user the server runs as has to be able to read it, and nobody else should. |
| `handshakes-a-second` | `20` | New connections a second from one address (IPv6: a /56), since each costs the processor about a millisecond. Addresses from which an agent has come in before, this machine and trusted-proxies have no limit. 0 means no limit. |

### `[functions]`

Functions for agents.

| Setting | Default | What it does |
|---|---|---|
| `off` | `[]` | Functions that no key gets, whatever its rights: ["players.list", "shop.\*"]. |
| `new` | `"all"` | Whether functions of a plugin that is not in the list below count at once ("all"), or wait for /soulmcp allow-plugin ("ask"). A key needs the right for them in any case. |
| `plugins` | `{}` | Plugins whose functions count or not: { shop = true, casino = false }. /soulmcp allow-plugin changes this. |
| `class` | `{}` | Other classes than the functions give themselves: { "shop.price" = "read" }. read changes nothing, change can be undone, danger asks a person first. |
| `interfaces` | `false` | Whether agents may call what plugins offer each other, not agents: plugins.api-list and plugins.api-call, which only the level full has. SoulMCP cannot tell what such a function does, so a person is asked each time. |
| `short-from` | `500` | From so many functions on that a key may use, every agent gets the short list and searches for the others, also Claude Code, which otherwise gets all: it reads the descriptions only when it needs them, but the names always, and those of 500 functions are as long as the whole short list. An agent that is connected keeps what it has until there are twice as many. 0 means never. /soulmcp key view decides for one key. |

### `[confirm]`

Questions to a person before an agent does something.

| Setting | Default | What it does |
|---|---|---|
| `default` | `"danger"` | What new keys ask for: "danger", "all" (changes too), "after-foreign-text" (changes too, for half an hour after the agent has read text of strangers). Only the console can switch the questions off, for a single key: /soulmcp key unlock. |
| `commands` | `["ban-ip", "deop", "op", "pardon-ip", "reload", "restart", "save-off", "soulshale", "stop", "whitelist off"]` | Commands about which a person is always asked, also where a key may run them by name: "op" for all lines that begin so, "whitelist off" only for these. Free commands and those that run others always ask. |
| `wait-minutes` | `10` | Minutes until a question without an answer means no. |
| `always-minutes` | `60` | Minutes for which "always" agrees to the same function for the same key. |
| `players` | `5` | Players an agent may kick, ban, let in, move or put on the whitelist without a question, in one call or in several within players-minutes. 0 asks for each. |
| `players-minutes` | `10` | Minutes for which these players are counted. |

### `[commands]`

Commands of the server and its plugins that agents run with command.run, always under the name of the key and never as the console. A key needs the right soulmcp.command.\<name> for each.

| Setting | Default | What it does |
|---|---|---|
| `free` | `false` | Whether the right soulmcp.command.\* counts, with which a key runs any command, also those that run others. Such a key can do everything here in the end, and a person is asked each time. |
| `nested` | `["debug", "execute", "function", "return", "schedule", "sudo", "test"]` | Commands that run others, so that their name does not tell what happens. A key may run them only while free is on. |

### `[limits]`

Limits for each key that has none of its own (/soulmcp key limit). 0 means no limit. /soulmcp key unlock lifts those of a single key, except the ones for the ticks and wrong keys.

| Setting | Default | What it does |
|---|---|---|
| `calls-a-minute` | `120` | Calls a minute. |
| `calls-in-a-row` | `20` | Calls right after each other before that counts. |
| `calls-at-once` | `4` | Calls at the same time. |
| `requests-a-minute` | `60` | Other requests a minute, which call nothing: the list of functions, the search in it, the start of a connection. The same for all keys. |
| `jobs-at-once` | `4` | Jobs that run at the same time: work that takes long, such as a backup. |
| `pictures-a-minute` | `20` | Pictures a minute. |
| `questions` | `5` | Questions to people that wait for an answer. |
| `questions-a-minute` | `6` | New questions to people a minute, so that nobody has to read one after the other from an agent that takes each of them back. |
| `tick-ms` | `2` | Milliseconds of a tick that all agents together may take on average for looking at worlds. |
| `backup-minutes` | `10` | Minutes between two backups an agent makes. The server keeps only some of them (backup.keep in soulshale.toml), and a new one pushes the oldest out. |
| `files-mb-a-day` | `100` | Megabytes of files a key writes in a day, plugins it installs included. |
| `blocks-a-call` | `5000000` | Blocks a single call changes, such as a build. Plugins can have a lower limit of their own, as SoulEdit has. |
| `blocks-an-hour` | `50000000` | Blocks a key changes within an hour, those of undo and redo included. While a build runs, all it may change counts. Not kept over a restart of the server. |
| `wrong-keys` | `10` | Wrong keys from an address within a minute until it is shut out for 10 minutes. A right key opens all the same. Addresses of this machine are never shut out; they only get a 429. |

### `[answers]`

How long answers may be. Agents pay for each word and lose sight of long ones.

| Setting | Default | What it does |
|---|---|---|
| `size-kb` | `20` | Kilobytes an answer has at most if the agent asks for no other size. |

### `[log]`

What agents do is written into log/\<day>.jsonl, refused calls too. Of a day with very much there are several files.

| Setting | Default | What it does |
|---|---|---|
| `days` | `90` | Days it is kept. |
| `size-mb` | `1000` | Megabytes all of it takes at most. The oldest file goes first. |
| `key-mb-a-day` | `20` | Megabytes one key writes in a day. After that its lines are short ones for the rest of the day: the function, what became of it, and only the hash of the input. So no agent pushes out what the others have done. Never more than a twentieth of size-mb. 0 means no limit; /soulmcp key limit has one for a single key. |
| `also-console` | `false` | Whether the console shows it as well, for servers that collect their log elsewhere. |

### `[events]`

What agents can wait for with events.wait.

| Setting | Default | What it does |
|---|---|---|
| `slow-ms` | `50` | Milliseconds a tick takes on average within five seconds from which on it counts as slow for server.slow. Above 50 the server falls behind. |

### `[private]`

What players say and do. You answer for what leaves the server through an agent.

| Setting | Default | What it does |
|---|---|---|
| `chat-lines` | `2000` | Lines of the chat that are kept for chat.read, in memory only, and only while there is a key that may read them. 0 keeps none, and events.wait tells of none. |
| `shown-commands` | `[]` | Commands of your plugins whose words log.read may show to every agent: ["home", "warp"]. The harmless commands of the game are known. Of all others only the name is shown, since what follows can be a message to somebody; soulmcp.see.private shows that, too. |
| `login-commands` | `[]` | Commands of your plugins whose words are passwords: ["unlock"]. log.read shows them to no agent, except with /soulmcp key unlock. Those of the usual plugins are known, such as /login and /register. |

### `[undo]`

What agents have done is kept so that it can be taken back, with undo.run by the agent or /soulmcp undo by a person. A deleted world is kept whole, in undo/.

| Setting | Default | What it does |
|---|---|---|
| `days` | `30` | Days it is kept. |
| `size-mb` | `20000` | Megabytes that deleted worlds and other files take at most. The oldest go first, and the question to a person names them. What alone is larger is not deleted at all. |
| `entries` | `1000` | Changes without files that are kept, such as the time of a world. |

### `[files]`

Files of the server, for keys that may use files.\*. Whoever may write files or install plugins can in the end do everything on this server, since a plugin is a program that runs in it.

| Setting | Default | What it does |
|---|---|---|
| `roots` | `{}` | Folders outside that of the server which such a key may enter, too, by a name of yours: { maps = "/srv/maps" }. A key needs the right soulmcp.files.\<name>; the level full has all of them. An agent writes the full path: /srv/maps/list.txt. |

### `[plugins]`

Installing plugins, for keys that may use plugins.install.

| Setting | Default | What it does |
|---|---|---|
| `sites` | `["cdn.modrinth.com", "hangarcdn.papermc.io", "github.com/hthoene"]` | Where plugins may be fetched from: the name of a site, or with the beginning of a path behind it. Always with https. Such a site may send on to another one, as GitHub does for its files. From github.com only files of releases are fetched. Empty: from nowhere, only files that are on the server already. |
| `size-mb` | `100` | Megabytes a plugin has at most. |

### `[messages]`

| Setting | Default | What it does |
|---|---|---|
| `prefix` | `"SoulMCP"` | The name in front of messages to players; its colours are in the section "colors". Or a whole beginning with colours of its own, such as "\<gold>Name\</gold> \<gray>:". "": none. |
| `default-language` | `"en_us"` | What players read whose own language has no texts, as its file is called: "de". |

### `[colors]`

The colours of messages. Each is black, dark_blue, dark_green, dark_aqua, dark_red, dark_purple, gold, gray, dark_gray, blue, green, aqua, red, light_purple, yellow, white, any other as "#ffaa00", or "none" for the colour of the text around it. With " bold" behind it the text is bold.

| Setting | Default | What it does |
|---|---|---|
| `text` | `"gray"` | Texts. |
| `hint` | `"gray"` | Hints, and the way out behind a refusal. |
| `value` | `"white"` | Values in texts: numbers, names, places. |
| `heading` | `"white"` | Titles of lists. |
| `name` | `"#e6b04a"` | The name in front of messages, and entries of lists that can be clicked. |
| `command` | `"#e6b04a"` | Commands and words to type or click. |
| `separator` | `"dark_gray"` | What separates parts: the sign behind the name, dots, arrows beside pages. |
| `error` | `"red"` | Refusals and mistakes. The faulty word is underlined as well. |

---

Written with `UPDATE_REFERENCE=1 cargo test --package=soulmcp reference`.
