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

### `/soulmcp version`

Shows the versions of SoulMCP and of the server.

- Permission: `soulmcp.version`

## Keys

### `/soulmcp key allow <key> <right>`

Allows a key more: a function, a group such as players.\*, or a right such as soulmcp.see.private.

- `key` – the name of a key
- `right` – a function, a group such as players.\*, or a right such as soulmcp.see.private
- Permission: `soulmcp.key.allow`

### `/soulmcp key confirm <key> <questions>`

Chooses when an agent has to wait for a person to agree. Only the console can choose never.

- `key` – the name of a key
- `questions` – one of: danger, all, after-foreign-text, never
- Permission: `soulmcp.key.confirm`

### `/soulmcp key create <name> <level> [client]`

Makes a key for an agent and shows what its program needs.

- `name` – a text; put it in quotes if it contains spaces
- `level` – a level: none, look, moderate, build, operate, full or one of the settings
- `client` – one of: claude, codex, other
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

Gives a key a limit of its own; 0 means none.

- `key` – the name of a key
- `what` – one of: calls-a-minute, calls-at-once, pictures-a-minute
- `most` – a whole number from 0 to 100000
- Permission: `soulmcp.key.limit`

### `/soulmcp key list [-p <page>]`

Lists all keys with their levels.

- `-p` – Another page (a whole number from 1 to 100000)
- Permission: `soulmcp.key.list`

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

### `/soulmcp key view <key> <list>`

Chooses whether an agent gets the whole list of its functions or searches in it.

- `key` – the name of a key
- `list` – one of: auto, short, all
- Permission: `soulmcp.key.view`

## Permissions

Operators have all of them, nobody else has any. What a key may do is no permission of a player, but
has names of the same kind: `soulmcp.fn.players.list` for a function. A player can give a key only
those they have themself.

| Permission | Default | Allows |
|---|---|---|
| `soulmcp.confirm` | operators | `/soulmcp details`, `/soulmcp no`, `/soulmcp yes` |
| `soulmcp.fn.<function>` | operators | Giving a key this function, such as `soulmcp.fn.players.list`. |
| `soulmcp.functions` | operators | `/soulmcp functions` |
| `soulmcp.functions.change` | operators | `/soulmcp allow-plugin` |
| `soulmcp.key.allow` | operators | `/soulmcp key allow` |
| `soulmcp.key.confirm` | operators | `/soulmcp key confirm` |
| `soulmcp.key.create` | operators | `/soulmcp key create` |
| `soulmcp.key.deny` | operators | `/soulmcp key deny` |
| `soulmcp.key.level` | operators | `/soulmcp key level` |
| `soulmcp.key.limit` | operators | `/soulmcp key limit` |
| `soulmcp.key.list` | operators | `/soulmcp key list` |
| `soulmcp.key.pause` | operators | `/soulmcp key pause` |
| `soulmcp.key.remove` | operators | `/soulmcp key remove` |
| `soulmcp.key.renew` | operators | `/soulmcp key renew` |
| `soulmcp.key.reset` | operators | `/soulmcp key reset` |
| `soulmcp.key.resume` | operators | `/soulmcp key resume` |
| `soulmcp.key.rights` | operators | `/soulmcp test`, `/soulmcp key rights` |
| `soulmcp.key.view` | operators | `/soulmcp key view` |
| `soulmcp.reload` | operators | `/soulmcp reload` |
| `soulmcp.see.private` | operators | Giving a key the right to see addresses of players. |
| `soulmcp.start` | operators | `/soulmcp start` |
| `soulmcp.status` | operators | `/soulmcp status` |
| `soulmcp.stop` | operators | `/soulmcp stop` |
| `soulmcp.version` | operators | `/soulmcp version` |
| `soulmcp.world.<world>` | operators | Giving a key what belongs to this world. |

## Settings

They are in `plugins/soulmcp/config.toml`; `/soulmcp reload` reads them again.

### `[listen]`

Where SoulMCP listens. Without a key it does not listen at all.

| Setting | Default | What it does |
|---|---|---|
| `address` | `"127.0.0.1"` | The address. Only programs on this machine reach 127.0.0.1. From another machine an SSH tunnel is the simplest way: ssh -L 25590:127.0.0.1:25590 you@server In a container it has to be 0.0.0.0, with allow-plain and -p 127.0.0.1:25590:25590. |
| `port` | `25590` | The port. Not that of the game. |
| `allow-plain` | `false` | Whether to listen on an address other machines reach although nothing is encrypted then: whoever is on the way can read the keys. Right behind a proxy that encrypts, in a private network such as WireGuard, and in a container. |
| `origins` | `[]` | Web pages that may call SoulMCP, such as "https://example.com". All others are refused. |
| `trusted-proxies` | `[]` | Addresses of proxies in front of SoulMCP. Only from them the header X-Forwarded-For says who an agent is. |
| `connections` | `32` | Connections at the same time. |

### `[functions]`

Functions for agents.

| Setting | Default | What it does |
|---|---|---|
| `off` | `[]` | Functions that no key gets, whatever its rights: ["players.list", "shop.\*"]. |
| `new` | `"all"` | Whether functions of a plugin that is not in the list below count at once ("all"), or wait for /soulmcp allow-plugin ("ask"). A key needs the right for them in any case. |
| `plugins` | `{}` | Plugins whose functions count or not: { shop = true, casino = false }. /soulmcp allow-plugin changes this. |
| `class` | `{}` | Other classes than the functions give themselves: { "shop.price" = "read" }. read changes nothing, change can be undone, danger asks a person first. |

### `[confirm]`

Questions to a person before an agent does something.

| Setting | Default | What it does |
|---|---|---|
| `default` | `"danger"` | What new keys ask for: "danger", "all" (changes too), "after-foreign-text" (changes too, for half an hour after the agent has read text of strangers). Only the console can switch the questions off, for a single key: /soulmcp key confirm. |
| `wait-minutes` | `10` | Minutes until a question without an answer means no. |
| `always-minutes` | `60` | Minutes for which "always" agrees to the same function for the same key. |

### `[limits]`

Limits for each key that has none of its own (/soulmcp key limit). 0 means no limit.

| Setting | Default | What it does |
|---|---|---|
| `calls-a-minute` | `120` | Calls a minute. |
| `calls-in-a-row` | `20` | Calls right after each other before that counts. |
| `calls-at-once` | `4` | Calls at the same time. |
| `pictures-a-minute` | `20` | Pictures a minute. |
| `questions` | `5` | Questions to people that wait for an answer. |
| `wrong-keys` | `10` | Wrong keys from an address within a minute until it is shut out for 10 minutes. Addresses of this machine are only slowed down. |

### `[answers]`

How long answers may be. Agents pay for each word and lose sight of long ones.

| Setting | Default | What it does |
|---|---|---|
| `size-kb` | `20` | Kilobytes an answer has at most if the agent asks for no other size. |

### `[log]`

What agents do is written into log/\<day>.jsonl, refused calls too.

| Setting | Default | What it does |
|---|---|---|
| `days` | `90` | Days it is kept. |
| `size-mb` | `1000` | Megabytes all of it takes at most. The oldest day goes first. |
| `also-console` | `false` | Whether the console shows it as well, for servers that collect their log elsewhere. |

---

Written with `UPDATE_REFERENCE=1 cargo test --package=soulmcp reference`.
