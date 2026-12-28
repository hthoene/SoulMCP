# SoulMCP: architecture plan

Basis: the behaviour specification of SoulMCP ("the specification"). State: 2026-12-24; Soulshale `dev` at `aef2b5cf3`, SoulKit 0.5.1, MCP 2026-07-28. Soulshale's code and documentation were read; nothing has been built or tried.

Soulshale was asked where all this belongs; their advice and what follows from it stands in section 15. Two things are asked of them, **(a)** a command sender that a plugin opens and **(b)** live console lines. Both are there since the version after beta.40; what waited for them is still marked.

| Mark | Meaning |
|---|---|
| **[T]** | tried or measured by us |
| **[R]** | read, not tried |
| **[A]** | assumption or calculated |
| **(a)**, **(b)** | needed this wish to Soulshale, section 16 |
| **M1** …, **V1** …, **P1** … | goals, questions of the trial, tasks: specification 19 and 20 |
| **MC1** … | work packages, section 14 |
| **G3** … | further gaps in Soulshale, section 16 |

## Contents

0. The plan in ten sentences
1. Alternatives for the whole
2. Crates and modules
3. The connection
4. From request to answer
5. The register of functions
6. Rights
7. Confirmation, jobs, events
8. Functions of other plugins
9. Pictures
10. Log, undo, stop
11. What comes from SoulKit
12. Native and WASM
13. Tests
14. Order of the work
15. Soulshale's advice, and what follows
16. Gaps in Soulshale
17. Risks

---

## 0. The plan in ten sentences

1. A plugin with its own small HTTP and MCP part on threads of its own, without an async runtime.
2. One register holds all functions, ours and those of others, in the same form.
3. The register, the keys and the settings together form one unchangeable state per key: its *view*. The list, the search and the check of a call use the same view, so a function cannot be hidden in one place and open in another.
4. A changed right makes new views and swaps them; there is nothing to forget.
5. A function says where it runs: beside the ticks, in a global step, or as a job; the core brings it there.
6. Functions of other plugins come through Soulshale's calls between plugins, described once by SoulKit's `record!`.
7. SoulMCP knows nothing about SoulEdit, SoulGuard and SoulPlots; they describe themselves, in a form that is not tied to SoulMCP.
8. Everything that changes something passes one gate: right, limit, confirmation, log, run, log.
9. Pictures are made from copies of chunks on a thread of its own, row by row.
10. A trial with eight functions decides about the protocol part, the grouping and the interface for authors before anything is built broadly.

## 1. Alternatives for the whole

| | For | Against | |
|---|---|---|---|
| **A plugin that listens itself** | all calls of Soulshale, no second program, same lifetime as the server | a restart breaks the connection for seconds | **chosen**; Soulshale advises the same, off by default and bound to `127.0.0.1` |
| Over the control socket or RCON | exists, gives the text of commands | made for panels outside the process, with full access and no rights for the single agent; plugins cannot add functions | not chosen; Soulshale advises against it, too |
| Part of Soulshale | is always there, sees everything | every server carries it; our pace depends on theirs | not planned there |
| Over the port of the game | works at hosts with one port | not encrypted, 8 connections an address, only GET, HEAD, POST, heads up to 8 kB [R] | only with G7 |

## 2. Crates and modules

```mermaid
flowchart TD
    plugin["soulmcp (cdylib)<br/>calls of Soulshale, our functions, commands"] --> core["soulmcp-core<br/>register, views, rights, gate, limits,<br/>keys, pages, log, MCP messages"]
    plugin --> http["soulmcp-http<br/>listener, HTTP, TLS"]
    plugin --> look["soulmcp-look<br/>pictures"]
    http --> core
    core --> ka["soulkit-api, module tools<br/>how a function is described"]
    others["SoulEdit, SoulGuard, SoulPlots,<br/>any other plugin"] --> ka
```

| Crate | Holds | Knows Soulshale |
|---|---|---|
| `soulmcp-core` | everything that decides; can be tested completely without a server | no |
| `soulmcp-http` | bytes to requests and back | no |
| `soulmcp-look` | chunks (as plain arrays) to PNG | no |
| `soulmcp` | the plugin; `functions/<group>/<function>.rs`, one file for each | yes |

**Why no crate `soulmcp-api`:** Soulshale advises an agreement that plugins can follow without knowing SoulMCP. `Tool`, `Tools` and the description therefore go into `soulkit-api`, which our plugins use already; another reader (a panel, a console) can use the same functions.

**A new function of ours is one file and one line in its group.** It consists of the records for input and output, the class, the text and the body; node, name, schema, page handling, log and check come from there. This is the same `Tool` that other authors use, so there is no second way.

## 3. The connection

### 3.1 Threads

| Thread | Exists | Does |
|---|---|---|
| Listener | while an active key exists and `stop` is not in force | accepts, checks the number of connections, hands over |
| One for each connection, up to 32 | from the first byte to the answer | reads a request, runs the core, writes the answer; waits if the call waits |
| Watcher | together with the listener | once a second: the file `STOP`, keys whose time is over, questions nobody has answered, programs that show one, a new certificate |
| Job | while a function runs that takes long, or that a person has agreed to | nobody may be connected for it any more |
| Pictures | while one is made | section 9 |

A connection that waits (`jobs.wait`, a stream that listens) keeps its thread: with 32 connections at most a waiting thread costs less than a second way to hold a connection, about 20 kB each. The exception is a call whose program is asking a person (section 7): that can take ten minutes, so its line is kept without a thread and written to by whoever has something to say. It still counts as a connection of its key. The log is written by the thread that has something to say; for **change** and **danger** the line has to be on the disk before the work begins anyway.

Stacks of 256 kB, of which only what is used takes memory. Without a key none of it exists (M1).

### 3.2 HTTP

Only what MCP needs: `POST /mcp`, and `GET`/`DELETE` answered with 405. HTTP/1.1.

| Rule | Reason |
|---|---|
| Head up to 16 kB, body up to 1 MB, 10 s for the head and the handshake before it, 30 s for the body | slow and huge requests |
| The key is checked **after the head and before the body** | strangers make us read 16 kB at most |
| `Content-Length` or `chunked`, never both; a repeated length, folded lines and spaces before the colon are refused | smuggling behind a proxy |
| One request per connection, then closed (`Connection: close`) | simple and safe; costs one round trip, on TLS two. Keep-alive can follow if S1 measures that it matters |
| `Origin` and `Host` checked | web pages that reach local services |
| `MCP-Protocol-Version`, `Mcp-Method`, `Mcp-Name` have to match the body | demanded by MCP [R] |
| The address of a client behind a proxy counts only from `trusted-proxies`; a request from this machine with `X-Forwarded-For` or `Forwarded` whose sender is not in there is refused | lockout and allowed addresses |
| 8 connections for each address (IPv6: each /64, and 16 for each /56) of strangers, from the first byte of the handshake to the end of the line. Proxies and this machine stand for many and are exempt | one address takes all places |
| **One more cuts the oldest instead of being refused**, and so does a new one when no place is left at all: then the oldest line of the customer with the most of them. Whoever has shown a key is never cut, a known address not for a stranger, and nothing waits while it holds a place | an agent shows its key within a round trip, a slow line would lock it out. Refused only if nobody can be cut |
| 20 handshakes a second for a customer without a known address | each costs about a millisecond of the processor |
| Whoever is refused by the head has 0.1 s to read it, whoever is let in and sends something wrong 1 s | without any wait the answer is lost while they still send |
| One key has as many connections as calls at the same time, and 6 more: 4 streams, 2 short requests; never more than three of four | heads whose bodies do not come |
| One place of eight is kept for addresses from which a key was accepted since the port is open; the last 256 are remembered | strangers with many addresses |

### 3.3 Own code or a library

| | Crates [T: `cargo tree`, Linux] | For | Against |
|---|---|---|---|
| `rmcp` 3.17 (official, Apache-2.0) with its HTTP server | 73, with tokio and hyper | both protocol generations, maintained, new parts soon | an async runtime in a plugin that shall rest; lists per key and lazily changing functions have to be fitted in; size |
| `hyper` 1.13 (MIT) and own MCP | about 40 [A] | HTTP in good hands | still async |
| `tiny_http` 0.12 | 11 with JSON | small | last release 2022 |
| **`httparse` 1.10 (MIT/Apache-2.0), own rest** | **18** with JSON, hash and random numbers | small, blocking, exactly the rules above | we maintain it; 1,500 to 2,500 lines [A] |

**Chosen: own code on `httparse`**, because the current MCP has no sessions any more: a request is a POST with a JSON object, an answer is a JSON object or a short stream. The conformance suite says whether we do it right, and a fuzzer whether it holds. **The trial decides (V1).** `soulmcp-core` does not see the difference: if we change to `rmcp`, only `soulmcp-http` and the messages are replaced.

TLS: `rustls` with `ring`, which SoulEdit uses already; there it added about 1 MB to the package together with the HTTP client [T]. It makes the package 0.6 MB larger, 2.95 instead of 2.33 MB [T]. Certificate files are read again when they change; the watcher looks once a second, and only if there are any. Each pair has its own configuration of `rustls`, so that no session outlives its certificate. `ring` has no key exchange that withstands quantum computers; `aws-lc-rs` has it, and brings a large build in C along for each of the five systems [A]. No ACME: a proxy does that better.

### 3.4 Protocol versions

The core works with one form of request (method, name, arguments, client, what the client can do, key). Two thin translators make it: one for 2026-07-28 (all in `_meta`, `server/discover`), one for 2025-11-25, 2025-06-18 and 2025-03-26 (`initialize`). For the older ones we issue no session id, which they allow [R], so there is no state in them either. When nobody needs the older ones any more, one file is deleted.

## 4. From request to answer

```mermaid
sequenceDiagram
    participant A as Agent
    participant W as Worker thread
    participant G as Gate (core)
    participant S as Server tick
    A->>W: POST /mcp, key
    W->>W: head, key, limits
    W->>W: body, JSON, function in the view of the key?
    W->>G: input checked against its description
    G->>G: rights, limit, confirmation, log line "begins"
    alt runs beside the ticks
        G->>G: run here
    else needs the server
        G->>S: next step, with budget
        S-->>G: plain data
    end
    G->>W: result, log line "done"
    W->>W: shorten, pages, JSON
    W-->>A: answer
```

**Where a function runs**

| Kind | Used by | Rule |
|---|---|---|
| **Beside** | files, log, search, pictures, audit | never touches the world directly |
| **Global step** | most reading functions | copies plain data and leaves; JSON is made outside. Share of the tick for all agents together 2 ms (`tick_time_left` is asked, too) |
| **In slices** | counting, searching | continues in the next tick |
| **Job** | everything above | section 7 |

A function gets a `Budget`; whoever has used it up is put aside. Looks at the world go one by one through `functions/tick.rs`: one that took longer than the 2 ms is paid for with ticks in which there is none, so that the average holds whatever a look costs.

Chunks are read through `capture_queued` and `read_queued` from our own thread [R], never by loading in a tick.

## 5. The register of functions

```text
Tool { name, node, title, text, input: Schema, output: Schema, class, marks, long, run }
Register { tools: sorted by name, each shared with its source, guides, index, resources, prompts, events }
View     { key, tools: indices }
```

- The register is rebuilt when a plugin comes, goes or is reloaded; that is rare and takes 2 ms with 2,000 functions [T]. It is made beside the ticks and swapped as an `Arc`; of several changes at once one is enough.
- A view is made when a key first calls after a change and dropped after an hour. The list is written when an agent asks for it, since only few get a long one. A stream that listens compares what the lists show and not their text. The order is fixed by name, which MCP asks for [R].
- **Forbidden means: not in the view.** `call`, `find_functions` and the list have no other source. The error for "forbidden" and "unknown" is made in one place that cannot tell the two apart.
- **Search:** the words of name, title, text and fields, their forms ("banned" → ban) and a small list of synonyms ("tps" → lag), scored by where they stand and how rare they are among the functions of the key. The first search after a change makes an index of all words for the register, so that further ones look only at the words that fit. Ours count a little more than those of plugins, and each further function of one plugin a little less. No model, no index file. V6: enough for 12 of 12 tasks. `scripts/bench/sentences.txt` holds what people and models ask for, and a test looks whether the right function is among the first three, with all functions there are and those that are planned (`scripts/bench/functions.txt`), alone and among 2,000 invented ones (`scripts/bench/many.txt`, specification 20.6). A real function takes the place of the planned one there; if it is not found any more, its text lacks the words people use.
- **Schemas** come from `record!`: name, type, documentation, may be missing, words, bounds. No `anyOf` at the top, no references, because some clients cannot do that [R].

## 6. Rights

```rust
enum Answer { Yes, Off, Key, Plugin, Missing(Node) }   // who said no, for /soulmcp test and the log
```

- Entries of level and key are sorted once into a list by exactness; the answer for a node is the most exact entry, "no" first. The result for every function is worked out when the view is made: a call checks one bit, then the rights that depend on the arguments (world, command, private data).
- **Order:** stop → `functions.off` → key → arguments. One function in the core; the table of the specification 6.3 and 6.5 is its test.
- **People** (creating keys, confirming, stopping) are players or the console and are asked with `has_permission` as everywhere.
- **Agents are not asked about in the permission provider.** It knows UUIDs of players only [R], and Soulshale advises against inventing some. If they offer programs there one day, it becomes one more step between key and arguments.
- **At once:** each change raises a number; a call whose view has an older number gets a new view first. Jobs check before each step. Streams that listen send `list_changed` for functions, prompts, resources and kinds of events, whichever the program wants.
- **`command.run`** (`commands.rs` in the core, `functions/command/`): one program for each running line, opened with `NewProgram`, level 0, under the name of the key. Its `permission` answers from the rights the call began with (`Commands::holds`): yes for the nodes that belong to the commands allowed by name, no for all others of the server; for nodes of plugins `soulmcp.permission.<node>`, else what everybody has. It may be asked on any thread, also inside our own `run_command`, so nothing there is locked. So the server itself refuses what the first word does not show, for example inside `execute`. The first word is resolved through `server_commands` (aliases, namespace) before. With `commands.free = true` and the right for it, the sender has level 4 and every node but `openbukkit.operator`. `scripts/orders.py` tries the ways around.
- **Locks** (`lock.rs`): `LOCKS` has each with its name, its text for the console and the place in the enum; commands, `keys.toml`, `key rights` and the log read that list. `View::is_lifted` answers for the view of a call, and only what a lock guards asks it: `Key::asks` and `Key::limits` for questions and limits, `View::hide` for texts. **A new lock is one entry, one text and the question at the place it guards.** All are in force unless `lifted` in `keys.toml` names them.
- **Who, where, how much** (`gate/behalf.rs`; `trust.rs`, `area.rs`, `usage.rs`). Before the arguments are checked, the gate takes the field `for` out of them and looks the player up in `Trusts`, a small table in memory: key, player, and codes that wait for an answer. Nothing of it is on the disk, so a restart ends it all. `Call::ended_by` asks before each step whether the player still trusts the key, as it asks about the rights; the event of a player who leaves takes them out of the table. The area is a part of the key and so of its view. Blocks are reserved before the work and settled after it (`Blocks`, a guard: what is never settled counts in full), in 60 slots of a minute for each key.
- **Bounds go to other plugins** in `_by` (`foreign/run.rs`), only to functions that list them in `heeds`. How far an order is, is asked without them.
- Soulshale keeps refusing `commands.blocked` and what only the console may change. `/soulmcp` refuses the sender kind of programs.
- **Fixed commands:** where the server has something only as a command, such as reading data packs again, a function runs one line that is put together from checked parts, never free text, with only the node for this line (`functions/command/program.rs`).
- **Measuring the ticks:** `server.lag` starts with `server::start_lag`, which gives a number, and waits until `ReportFinish` has told the end of it (`heard.rs`); the figures are those of `server::report` with the same number. The server has one measurement at a time and refuses a second one, whoever has started the first.
- **Lines of the console:** the handler of `ServerLog` rests until somebody follows `log.warned` or `log.written`; then the server copies its lines for us, before that it copies none. `server_log::live` leaves the chat out and shortens what SoulMCP has written, `told_events` hides the rest for each key. Nothing on this way may log.

## 7. Confirmation, jobs, events

**Confirmation.** A waiting question holds the function, the *checked* input, its SHA-256, the text for people and a time limit. A yes starts exactly this input; nothing is parsed a second time. Before it starts, the rights are checked again. For the agent it is a job with the state `waiting for a person`, so every client can wait for it.

**Before a person is asked** the function looks whether the call can work (`Own::check`): what does not exist or cannot be done is refused at once, without a question. What it answers is a `Question` of four parts: our own text, which says exactly what would happen (how large, who is there, kept until when); what the plugin says, if the function is not ours, and the words of the agent that somebody will read, which people see apart and marked; and the facts a yes counts for beside the input. A function that has nothing to say there but a preview is asked for that, also one of another plugin; without either the question is its title. The agent reads the same sentence as `what` in its waiting answer. The check comes again right before the function runs, since minutes may have passed until the yes, so the body need not repeat it; a fact that was not in the question then (`Call::still_fits`) asks anew, as a job of its own, so that nobody who still answers the old question agrees to the new one. It can also ask for a yes itself where the class does not, such as for a change of very much. A key that never asks, and a function a person has agreed to for a while, are not held up by that.

**In the program of the agent** (`gate/program.rs`). If the key has `ask-in-program` and the program declares that it shows forms, the same waiting job is shown there, too. Nothing waits for it: a table holds which program shows which job, and an answer goes through the same `Jobs::take` as a yes in the game, so only the first one finds a job to take.

| | MCP 2026-07-28 | 2025-11-25 and older |
|---|---|---|
| Asks | the call ends with `input_required` and the form | `elicitation/create` on the stream of the call, which is kept without a thread |
| Answers | the same call again, with `requestState` and `inputResponses` | a POST of its own with the id of the question |
| Is told that it is settled | when it calls again | `notifications/cancelled`, then the result of the call |
| Bound to | key and token | key, token and `Mcp-Session-Id` |

The token is the number of the job and 128 random bits. Sessions exist only for this: a name `asks-…` is given to older programs that show forms, and nothing is stored for it, so it outlives a restart. The form has one choice, no or yes, with no first: a form without a field is agreed to by pressing enter in Codex. The choice has to come, or it is no answer. `Gate::settle` brings all programs up to date, at once when a question is answered and otherwise once a second in the watcher; it never waits for a line another thread is writing to.

The text for people is cleaned. The agent's own words ("because …") stand below it, marked as such.

**Jobs.** What takes longer than a moment is a job: a function marked `long` runs on a thread of its own, and whoever called it waits 5 seconds. If it has ended by then, the agent gets the answer as always and there was no job; if not, it gets the number, what the job does and how far it is. So a number an agent knows is in the list from the first moment, and the function does nothing for it. In its body it calls `call.go_on()?` before each step, which is an error once the job was cancelled, SoulMCP stops, or the key has lost the right, one of its worlds or itself, and `call.is_at(share, "saving north")` to say how far it is. What cannot be stopped goes on to its end.

`Jobs` holds at most 64, and if there are more the oldest result goes of the key that has the most: number, key, function, what it does, state, share done, result (up to 60 kB, one hour). `jobs.list`, `jobs.wait` and `jobs.cancel` see only those of their own key, and nobody is asked before a job is cancelled. Of the same call made twice while the first one runs there is one job. A question to a person is a job as well, and work that finds out that it needs a yes becomes one.

**After a restart** the numbers go on behind the last one, which stands in `log/last-job`, so none comes twice even if its lines are gone. What had begun and has no end in the log is reported to its key as cut off, for a day: it may have happened in part. A question without an answer has done nothing. This is read before the first agent can connect, from the last 64 MB of the last seven days.

MCP's Tasks are a second front to the same list (`gate/tasks.rs`): the id is the number of the job and a hash over the key, so nothing about them is kept.

**Events** (`events.rs`, `gate/happened.rs`). A ring of 1,000 entries, 1 MB at most, each with a running number that also goes up over a restart. Whoever tells one never waits for a reader. For each kind it is known up to which number something is gone, so an agent hears exactly when it has missed something of its own kinds. What a key may not read is hidden when it asks and not when it happens, since each key sees something else. `Call::wait_events` and `events/poll` read the same ring.

- **A handler of Soulshale** (`functions/happening.rs`) is switched on with the first agent that waits for its kind and rests 10 minutes after the last (`Runner::follows`, `set_armed` [R]).
- **A new kind** is a line in `happening::kinds` with the function whose right counts, and a `tell` where it happens. Warnings of the log (R99) will be exactly that.
- **Kinds of plugins** (`foreign/news.rs`): events of other plugins can be subscribed to only in `load`, when it is not known which there are. So the plugin keeps the last ones, and the watcher asks for them once a second, and only while somebody follows one of its kinds. After a minute without a question the plugin keeps nothing.
- **Resources and prompts** (`functions/more.rs`, `gate/beside.rs`) stand in the register beside the functions they need. The view leaves out what the key lacks a function for.

Chat is only kept while `chat.read` is allowed for at least one key (`functions/chat/ear.rs`): each change of keys and each second it is looked whether that is so, and the handlers rest otherwise.

## 8. Functions of other plugins

The basis exists: Soulshale's calls between plugins (`soulshale.interop`), which work for native, WASM and Java plugins, and SoulKit's extensions (architecture 13), which find a plugin whichever starts first. The interface of a plugin is called `<plugin>:tools`; SoulMCP finds it through `apis()` and `PLUGIN_API_ADDED`.

```mermaid
sequenceDiagram
    participant P as Plugin "shop"
    participant S as Soulshale
    participant M as SoulMCP
    P->>S: offers "shop:tools" with describe and its functions
    S-->>M: PLUGIN_API_ADDED
    M->>P: describe
    P-->>M: names, texts, fields, classes
    M->>M: check, new register, new views
    Note over M: agents that listen hear "the list has changed"
    M->>P: price {item, _by: {...}}
    P-->>M: {coins: 12.5}
    P--xS: is switched off
    S-->>M: PLUGIN_API_REMOVED, functions disappear
```

| Point | Decision |
|---|---|
| Functions | each one a function of its own in the offer. **`change` and `danger` are always *restricted***, `read` is open unless it is marked as private; `describe` is open, because it gives no power. The helper in SoulKit does this from the class, so an author cannot forget it |
| Data | CBOR as everywhere between plugins, up to 1 MB [R]; JSON is made only at the edge. `soulkit-api` gets the conversion in both directions |
| Description | functions (name, title, text, JSON Schema of input and output, class, further nodes, marks) and guide; the version of the interface is that of the agreement. Since 1.3 also resources, prompts and kinds of events, each with the functions it leans on. Unknown fields are ignored, so that newer plugins work with an older SoulMCP |
| Who calls | The caller is SoulMCP, which Soulshale vouches for (`caller()`). The field `_by` names the agent, whether a person confirmed, and `preview`. A plugin that relies on `_by` has to look at `caller()` first, since any plugin can write such a field; the helper does that |
| `Unclear` | **never called again.** The agent gets "it is not known whether this happened, look first", the log the same. `NotFound`, `Disabled`, `Denied` and the like did certainly not run |
| Long work | the function answers late, up to 30 s, or with the id of an *order*: the work goes on there. The thread of the job then asks the function `order` of the same interface once a second how far it is, passes that on, and tells it to stop once the job is cancelled or the key may not do it any more. If the plugin goes or does not know the order any more, the agent hears that a part may have happened. No event is used for the end: the SDK can subscribe to events of other plugins only in `load`, when it is not known which there are, and an event would not say how far the work is |
| Refusal | SoulKit's `{refused, text}`; the text reaches the agent, cleaned |
| Question | `{ask, text}`: nothing has happened yet; the gate of section 7 asks a person and calls again with `_by.confirmed` and the same input |
| Raw data (pictures) | a field of bytes with a type |
| Limits | 128 functions (SoulKit allows 256 entries), 64 kB description. Nobody waits for `describe`, so it needs no limit of its own |
| Java | the same two calls; the reference holds an example. A small library only if V4 says that it is needed |
| Lines for an author | specification 16.2; V4 measures it |

**In our plugins** the functions lie in the repository of each plugin (`<plugin>/src/tools.rs`); they need only `soulkit-api`, which is there already. They call the same code as commands and the interface for plugins. SoulMCP's version does not depend on theirs.

Soulshale plans no register of its own for now; a helper in the SDK may follow. Then the module in SoulKit becomes a thin layer on it, and authors do not notice. The agreement is written down so that somebody without SoulKit can follow it, and offered to Soulshale for its documentation.

## 9. Pictures

Soulshale draws no pictures and does not want to; it gives the colours and the blocks in bulk, which is enough.

**From above** (built: `soulmcp-look`, `world.map`). For each column the uppermost visible block, its `map_color` [R], light or dark by the height of its northern neighbour, water by depth. In the nether the picture begins below the roof, elsewhere `below` can say so. Chunk after chunk: a 512 × 512 area needs 1,024 chunks, but only one row of chunks at a time (32 × about 100 kB [A]) and the picture (1 MB). PNG with the `png` crate, which SoulEdit has.

**At an angle, or from a point** (built: `soulmcp-look/src/view.rs`, `world.view`). A ray for each pixel through a packed copy of the area (at most 128 × 160 × 128, 2 bytes a block = 5 MB), shapes from `state_outline`, light by the side of a face. Where the area ends in the ground the cut is dark. It takes nothing of a tick: 0.2 s for 48 blocks, 1 s for 128, up to 4 s from a point, on a machine with five times as much to do as it has cores.

**Searching** (`functions/world/search.rs`) reads row by row like `world.blocks` and keeps only the nearest it will tell, in a heap; the others are counted. 256 blocks around a place took 0.3 s, nothing of it in a tick. Texts are read from the NBT of a block entity in `functions/writing.rs`, also in boxes in chests.

**Finding biomes and structures** (`functions/worlds/find.rs`) runs on the thread of the call, one search each as `/locate` does it, and the world ticks on. Nobody can stop a search once it runs.

**As text** (`functions/world/area.rs`). `world.blocks` and `world.heights` copy a box row by row of chunks beside the ticks, never load or generate one, and say how many are missing. Each section is counted by the numbers of its palette, so a name is looked up once and not for each block. An answer stays within `answers.size-kb`.

**The game** (`functions/game/`). `game.lookup` reads registries, tags and recipes, from any thread and without a world. Nothing is kept: a recipe costs a walk over all of them, about 10 ms beside the ticks. English names come from the language file of the server (`names.rs`). Where a function takes the name of a block or a kind, the id counts first, then a tag, and the English name only if no id fits.

**Displays** (`functions/scoreboard/`, `bossbars/`, `advancements/`). The scoreboard, the bars and the list of advancements can be read and changed from any thread. Before a change `scoreboard/kept.rs` copies exactly the parts it touches into `undo/`, with the scores or members only if the objective or team goes; taking back does the same in the other direction. 2,000 scores were read in 2 ms, removed in 6 ms and put back in 7 ms, all beside the ticks. What belongs to a player or an entity is read and changed in the tick of its world: `advancements.*`, `entities.get` and `entities.change` took at most 0.3 ms there, with a load of 62 on 16 threads.

Grid, numbers and the frame are drawn with a small font of our own. One picture at a time; everything is freed afterwards.

## 10. Log, undo, stop

- **Log:** lines go through a bounded queue to the thread that writes. For *change* and *danger* the call waits until the line "begins" is written; if writing fails, the call is refused, not carried out in silence. Cleaning of secrets happens before the queue.
- **Undo** (`undo.rs` in the core, `functions/undo/` in the plugin): `Undo { number, key, function, how }`. `how` has a kind and its data. The first kind is another call of ours with other input, which covers every old value (`worlds.set` as it was, `players.unban`); others keep a folder or name an edit of SoulEdit. A new kind is one file and one line in `WAYS`.
  - A function calls `Call::can_undo` before it changes anything and `has_happened` afterwards. The number then stands in the log by itself. If the function fails in between, the entry is forgotten.
  - `undo/<number>.json` is on the disk before the work begins; `undo/<number>/` holds what is kept and gets it by one rename. So a crash leaves no doubt: an empty folder means that nothing has happened, or that it was taken back.
- **Lists of the server** (`functions/players/access.rs`): bans, whitelist and its switch.
- **A deleted world** (`functions/worlds/extra.rs`): players out, unload and save, wait until the server has let go of it, write the entry, then move the folder. Beta 39 still finds an unloaded world by its name, so what counts is `LOADED` of its handle. The look at that, the look for a backup and the rename are one task on the global owner, where no backup or world can begin. So the world is whole in exactly one place, whenever the server dies. `scripts/agents.py killed` tries it. If anything fails before the rename, the world is loaded again.
- **Stop:** one atomic value, read before each request and each step of a job, set without any lock; the state is kept in a file. Connections are shut down from outside.
- **Files** (`soulmcp-core/src/files/`, without a server): a path is followed step by step, each folder opened in the one before and held open (`openat` with `O_NOFOLLOW` through `rustix`; on Windows by handles that keep others from renaming the folder). Links are read and followed by our own steps, so each stays below its root. `Place` is where this ends: every later step works in the folder that was looked at, never by a path. Whether something belongs to a world or to SoulMCP is decided by the number of the folder on its disk, so other names for it change nothing.
- **One way to change files** (`files/put.rs`, `functions/files/change.rs`): something goes into the folder of an undo entry, something comes, or both, and nothing else is there. What comes is first whole in `plugins/soulmcp/incoming/`, then beside its place, then renamed. Writing, deleting, installing and taking back all go through it, one at a time. `scripts/agents.py files` kills the server meanwhile.
- **Data packs** (`packs.rs` in the core, `functions/datapacks/`): the core says what a path in a pack is, looks at each line of a function (`Bounds`) and gives a pack another version (`Trial`). Its file `datapack-trial.json` is written before anything moves and goes once the server has read the pack; `Trial::recover` in `load`, which runs before the server looks for packs, takes back what is still in it. `reload.rs` has the server check the packs (`begin_check_packs`, with the version that comes still in our folder, under the name of the pack) before anything is written down or moves, then begins the reload with `reload_packs` and waits for the `ResourcesReloadFinish` with its number. The end can come before the number, so the handler keeps all ends from before the call on, and no lock is held over it. Both waits look every 100 ms whether SoulMCP is stopping; the check can be given up, a reload that has begun cannot. Folders move only on one disk: if the world lies on another one than `plugins/soulmcp`, nothing is written. `scripts/packs.py` tries it, `killed` kills the server meanwhile.
- **Hidden values** (`files/mask.rs`): the text is hidden line by line from the beginning of the file, since a section or a name above decides. Written back, a line with a mark has to be one of the old lines as it was shown, and is checked again in its new place.
- **Crash:** at the start jobs that began and did not end are found in the log and reported to the key as interrupted (section 7).

- **Blocks and entities** (`functions/undo/block.rs`, `undo/entities.rs`): what a chest or an animal carries must never be there twice or be lost. A block is changed only if what stands there is still what was looked at, in the same tick. Entities go in batches of 100, each written into the entry before the next; coming back, the file goes first and then they spawn, with their old ids, so that one that is there is not made again.

## 11. What comes from SoulKit

| Part | State |
|---|---|
| Commands, settings with checks, messages, extensions, orders, refusals, pages | there |
| **Module `tools`**: `Tool`, `Tools`, the description | there, in `soulkit-api` (section 2) |
| **JSON Schema and JSON ↔ data from `record!`** | there, in `soulkit-api`; also useful for the generated reference |
| `record!` with an example, bounds and a title for a field | small addition |
| Files opened step by step (section 10) | stays here until a second plugin needs it |
| Fetching from the web safely | there: `soulkit-web`, also for SoulEdit |
| HTTP server | stays in SoulMCP until a second plugin needs it |

## 12. Native and WASM

SoulMCP is only native. A WASM plugin has neither threads nor sockets; the layer's `network.http` answers on the game's port only, without encryption [R]. A second build would be another product with worse protection.

**Plugins built as WASM add functions like all others**, with the same source. The operator allows the call with the right `plugins.call.<id>`, as Soulshale demands [R].

## 13. Tests

| Where | What |
|---|---|
| `soulmcp-core` | table of rights; all functions × all levels as a stored list, so that a change of a level is seen in the review; pages while entries come and go; budgets (M8); secrets; forbidden = unknown, byte for byte |
| Search | the sentences of the bench against all functions, those there are and those planned, without a model (section 5) |
| `soulmcp-http` | cases of smuggling, slow clients, wrong headers; fuzzing of head, body and JSON |
| `soulkit-api::tools` | descriptions with faults, too large, names twice; class and *restricted* always fit together; from native, WASM and Java |
| `scripts/orders.py` | commands under the name of a key without rights, with a few and with all: other names, namespaces, `execute`, a command block set by one, two in one line, a plugin that allows programs and one command that does not, questions, our no against free commands; the measurement of the ticks; the console as it is written, with hostile lines; plugins off and on, and SoulMCP never |
| `scripts/building.py` | SoulMCP with SoulEdit, SoulGuard and SoulPlots: a build in steps, preview, undo, redo, owned places left out and asked for, copies and schematics, biomes and entities, worlds of a key, its area and its blocks an hour, the emergency stop in the middle of a huge build; for a player: who can agree, their regions, plots and undo, an operator without a bypass, an end in the middle of a build and before a late yes |
| `scripts/pages.py` | SoulMCP with the example shop of SoulPanel and SoulGuard: pages found by a word, three prices in one change, a conflict, undo, the flag of a region as SoulGuard shows it, a hostile greeting marked as foreign, regions of a closed world; killed in the middle of a change, a plugin whose pages answer late or never (`scripts/slow`), the shop as WASM and in Java, the settings of SoulEdit |
| `scripts/together.py` | SoulMCP with SoulEdit, SoulGuard, SoulPlots, SoulWorlds and SoulPanel at once: edits over a plot and a region by a player and an agent, worlds that are cloned, deleted and brought back with what belongs to them, flight between world, region and plot, a change on the pages of each, killed while three of them work, each reloaded while the others go on, and what all cost while nobody is there |
| `scripts/places.py` | the functions of SoulGuard and SoulPlots, native and as WASM: whose place it is, claims, flags, a preview, a question before a plot is cleared, refusals |
| `scripts/crowd.py` | 50 players who trust three of ten keys each, and all build at the same time: only their own regions, limits and undo; ticks |
| `scripts/model.py` | by hand: a server and a small client through which a real model gets a task of a player |
| `scripts/extensions.py` | SoulMCP and the example `shop` in its three builds: found, rights, resource, prompt, event, price, preview, refusal, question and yes, work that goes on, listed and cancelled, reload, shut out and let in |
| `scripts/orders.py` | commands under the name of the agent with no, few and all rights, free commands, `lag`, live lines of the console with hostile ones among them, plugins off and on |
| `scripts/packs.py` | data packs that are new, changed, broken, hostile, switched and taken back, a dimension with its biome over a restart, and a server killed before it has read one; functions between plugins; long calls as tasks |
| `scripts/hears.py` | events, resources and prompts with players: told while they wait, hidden words, a right that goes meanwhile, a question and its yes, and the extension of MCP for events |
| `scripts/agents.py` | a real server as agents see it: both forms of the protocol, a right taken away while connected, lockout, emergency stop, question to a person, also one answered in the program (`in_program`); a world deleted and brought back, also with the server killed meanwhile; players who are told, moved, sent away, banned and let in, and what is kept of the chat (`scripts/tester.py` plays them). A folder has one server at a time: two take each other's journal away, and the save at the stop fails with "No such file or directory" |
| Conformance suite | by hand when the protocol part changes. It sends no key, so a proxy in front adds one. What asks for the suite's own example functions, prompts or resources does not apply |
| `scripts/tasks.py` | P1 to P12 with a real model, by hand before a release: prepares the world, starts Claude Code without a surface, checks the state of the server, writes the table |
| Cost | M1 to M6 on the build server; no load on the shared test server |

A security review by somebody who did not write it, before S2 goes out: at least the connection, keys, rights, files, confirmation.

## 14. Order of the work

```mermaid
flowchart LR
    MC1 --> MC2 --> MC4
    MC1 --> MC3 --> MC4
    K9 --> MC3
    MC4["MC4 trial"] --> D{"V1 to V7"}
    D --> MC5 & MC6 & MC7 & MC8
    MC5 & MC6 & MC7 & MC8 --> MC9["MC9 review, first version"]
    MC9 --> MC10 & MC11 & MC12 & MC13
    MC11 --> MC14
    MC9 --> MC15 & MC16
    A(["(a) in Soulshale"]) -.-> MC17
    MC8 --> MC17 --> MC16
```

| Package | Contents | Needs | Step |
|---|---|---|---|
| **MC1** Foundation | repository, crates, settings, commands, quick check; `Tool`, register, views, rights with the whole table | | S1 |
| **MC2** Connection | `soulmcp-http`, both protocol generations, keys, limits, lockout, stop, conformance | MC1 | S1 |
| **K9** SoulKit | module `tools`, schema and JSON from `record!`, the agreement in writing | | S1 |
| **MC3** Extensions | finding, asking, calling; `shop` as native, WASM, Java | MC1, K9 | S1 |
| **MC4** Trial | 6 to 8 functions, map picture, confirmation, log; measurements and V1 to V7; report with yes or no | MC2, MC3 | S1 |
| **MC5** Finding and long work | `find_functions`, three doors, jobs, undo | MC4 | S2 |
| **MC6** Players and chat | specification 12.3 (S2), 12.4 | MC4 | S2 |
| **MC7** Worlds and blocks | 12.6 (S2) with `worlds.delete`, `game.lookup` | MC4 | S2 |
| **MC8** Server | log file, backup, restart, settings of the server | MC4 | S2 |
| **MC17** Commands | `command.run`, the fixed commands with their functions (lag, plugins, settings, schedule, restore) | MC8, **(a)** | with (a), S2 at the earliest |
| **MC9** First version | TLS, clients tried one by one, tasks P1 to P12 as far as possible, security review, documentation | MC5 to MC8 | S2 |
| **MC10** Files, settings, plugins | 12.9 (S3, S4) as far as it does not need (a) | MC9 | S3, S4 |
| **MC11** Building (built) | functions in SoulEdit; there also shapes, several steps as one undo, and edits without a player that leave out what belongs to somebody (asked through SoulGuard and SoulPlots) | MC9 | S3 |
| **MC12** Events, resources, prompts | warnings and errors of the log with (b) | MC9; (b) for one kind | S3 |
| **MC13** Pictures at an angle, search, entities | | MC9 | S4 |
| **MC14** SoulGuard, SoulPlots | one package in each repository | MC11 as a model | S5 |
| **MC15** Displays, game data, single entities; spawn points; deleting messages | 12.8 | MC9 | S5 |
| **MC16** Installing, data packs, foreign interfaces, Tasks: done. OAuth | | MC10, MC17 | S6, S7 |

### The decision for the broad build

Decided on 2026-12-25, after V1 to V7 (specification 20.5): **SoulMCP is built broadly.** Six of the seven questions were answered with yes. V5, the tasks, was not, for one reason: nothing offered to delete a world, so four of five runs asked for its folder by a path they had guessed. Therefore:

- `worlds.delete` comes first in MC7, as a function of its own.
- MC5 to MC8 are built side by side on `main`. What needs a later Soulshale than the released one waits for its release and holds nothing else up; version 0.2.0 is for Soulshale 0.1.0-beta.40.
- The check of a call before a person is asked lands before the rest of MC5, because the other packages fill it in.
- The runs with models are repeated before the first version goes out. Done on 2026-12-25: a world was deleted in 7 of 7 runs, with the yes of a person (specification 20.5).

### What the runs with models ask of the packages

Seven runs of a model at `scripts/bench.py` (specification 20.5). The planned functions there only gave fixed answers, so what did not fit together in them is no fault to repair but something the real ones have to get right:

| Package | Has to |
|---|---|
| **MC5** jobs, undo | know every job number another function has given, from the first moment (`backups.create`), and say what it does and how far it is. `undo.run` covers `worlds.delete` |
| **MC5** questions | check a call before a person is asked: what does not exist or cannot work is refused at once. The question and the waiting answer say what exactly would happen (the world is loaded, so many files, kept until when), from the preview where there is one |
| **MC5** search | put the right function among the first three for each sentence of the bench, also with all plugins there |
| **MC6** bans, whitelist | say when nothing had to be done (`players.unban` for somebody who is not banned); `players.whitelist list` answers the names, not only how many |
| **MC7** `worlds.delete` | be a function of its own, of the class danger: takes the name of a world, says in the question how large it is and who is in it, unloads it, and keeps its folder in `undo/` so that `undo.run` brings it back. Until it exists four of five runs asked for its folder to be deleted, by a path they had guessed. With it `worlds.load` and unloading. Where SoulWorlds runs only one of the two is offered |
| **MC7** `world.blocks` | count exactly the box that was asked for, both corners included |
| **MC8** log, backups | `log.read` with a level answers only this one and worse ones. `backups.create` says what is in the backup and what is not (settings, plugins), since people say "everything" |
| **MC8** performance | `server.status` says which memory it means, and with `memory-parts` what takes it. `server.lag` gives the tick time of each world, chunk, kind and plugin |
| **MC10** settings | `config.set` says that `server.set` changes what counts at once. In five of seven runs the planned one was taken for the view distance |
| **MC10** files | `files.delete` and `files.move` refuse the folder of a world and name `worlds.delete`; they refuse a path that does not exist before anybody is asked |
| **MC17** commands, schedule | `command.run` and `command.help` are not in the list of a key that may run no command. `schedule.add` answers when it runs next, in the time of the server and in UTC, and `schedule.list` has it at once |
| **S3** `audit.read` | show the calls of the same conversation, too, as `/soulmcp log` does |

After the trial four people can work side by side, each in folders of their own. SoulEdit, SoulGuard and SoulPlots keep precedence: SoulMCP needs from them only `tools.rs`.

## 15. Soulshale's advice, and what follows

Their answer describes `dev` as read, is advice and no promise. What the plan relies on was checked at the same commit.

| Point | Advice | In the plan |
|---|---|---|
| Place | a native plugin, off by default, on `127.0.0.1`; no control socket, no RCON | as planned: without a key nothing listens |
| Agent as sender | partly there; an issue is welcome | there since beta.41: a program with a name, rights and output of its own, never the console |
| Rights without a player | not there; no invented UUIDs; SoulMCP keeps rights and groups itself, everything denied until allowed | section 6; our first idea of a UUID for each key is dropped |
| Functions of other plugins | `interop`, an agreement `<plugin>:tools` with `describe`, changing ones restricted, pass on the agent's name, never repeat after `Unclear` | section 8, all taken over |
| Administration | few calls; much only as commands | specification 12, column *Today*; fixed commands with (a) |
| Live console lines | there since beta.41 | `log.warned` and `log.written`; `log.read` reads the file for what was before |
| Installing | file and `plugins load`; pins keep refusing | specification 12.9; native plugins need a restart |
| Pictures | from above in the plugin; no 3D in the server | section 9; both are made in the plugin |
| Safety | a list *never*, a list *only after a person agreed*, free lines off by default, hashed keys, limits, a log of our own | specification 7.3: *never* is the default, as locks, and the owner decides |

## 16. Gaps in Soulshale

Checked at `aef2b5cf3`. None of these is worked around. Soulshale has answered those with an answer below on 2026-12-25. **No date is promised for any**, so the plan does not count on one.

| | Missing | Needed for | Weight | Answer |
|---|---|---|---|---|
| **(a)** | a command sender that a plugin opens, with name, level, permission answer and output | `command.run` and all functions that Soulshale has only as commands | **highest** | there: `NewProgram`, `soulshale.commands` 1.16, since beta.41 |
| **(b)** | live console lines in batches | waiting for warnings and errors | middle | there: `event::ServerLog`, `soulshale.events` 1.96, since beta.41 |
| **G3** | list of all plugins with state and error; on, off, load as calls | `plugins.list`, `plugins.enable`, `plugins.disable`, `plugins.load` | middle | there: `plugins::all`, `set_enabled` and `load`, `soulshale.lifecycle` 1.3, since beta.41 |
| **G4** | named backup, restore as calls | the same | low once (a) is there | the list is there: `backups::list`, `soulshale.backups` 1.0, since beta.41, `backups.list`. The rest: yes, as a part of a larger plan for backups; named ones are never rotated away |
| **G5** | results of `lag`, `profile`, `memory` as data | the same; numbers are safer than text here | middle | there: `server::report`, `soulshale.server` 1.20, since beta.41. A measurement begins with `server::start_lag` (1.21), and `ReportFinish` (`soulshale.events` 1.103) tells its end: `server.lag`. `server.status` has the parts of the memory; `profile` is for people who write plugins |
| **G6** | settings: catalogue, set, secret or not, needs a restart; the same for the schedule | the same | middle | yes, large, not scheduled; a secret is named without its value, several settings change in one call |
| **G7** | encrypted HTTP for plugins on the game's port | rented servers with one port | middle | yes, later and small: the owner gives certificate and key as files, without them it is off. Not through Soulshale's tunnel |
| **G8** | a connection to a plugin wakes the sleeping server | agents at night | | **no**, struck from the plan: every scanner of ports would wake it. Who wants agents at night switches the sleep off or uses `server.keep_awake` |
| **G9** | a ban with an end and a source | `players.ban` for a time | low | there: `server::ban` with `Ban`, `soulshale.server` 1.17, since beta.41. With `Ban::created` (1.18) one that is taken back keeps its date |
| **G11** | reading the texts of `Player::client` without `unsafe` | the address of a player in `players.list`, for keys with `soulmcp.see.private` | low | on `dev`: `Player::client_details()`, comes with the next release |
| **G12** | since when the server runs | `server.status` | low | on `dev`: `server::uptime()`, comes with the next release |
| **G10** | texts and schema in the list of functions plugins offer | plugins without `<plugin>:tools` | low | no: `describe` of the agreement (section 8) is enough and stays; the SDK writes it now (`offer_tools`) |
| **G13** | subscribing to an event of another plugin after `load` in the SDK; the server itself allows it | hearing from plugins that are only found later | low, orders do without | there: `ctx.on_plugin_event`, SDK 2.2.0; not needed, orders stay |
| **G14** | the current `pause-when-empty-seconds` | undo of `server.set`, and saying how it was | low | there: `pause_when_empty`, `soulshale.server` 1.16, since beta.41 |
| **G15** | how far a backup is, and an answer when none begins | `backups.create` as a job | low | why one has failed is there (`reason`, `soulshale.events` 1.89, since beta.41); the rest is handed on |
| **G16** | the statistics of a player who is away | `players.get`; until then it reads the file of the game | low | handed on |
| **G17** | the names on the whitelist | `players.whitelist` finds the names of those who have never been here only while the server remembers them | low | calls without `unsafe` are there (`server::ban_ip`, `add_to_whitelist`, `set_whitelist_on`), since beta.41; the names are handed on |
| **G18** | reading an advancement in the SDK | `advancements.list` | low; one file reads the record of the ABI with `unsafe` | reported; for recipes there: `Recipe::get`, since beta.41 |
| **G19** | Minecraft's own names of blocks, items and the like, which the server has in English | `game.lookup`, `advancements.list` | low | there: `translations::vanilla`, `soulshale.translations` 1.1, since beta.41 |
| **G20** | whether a line of the console was typed there, for commands and `ServerCommand` | lifting locks and other things only the console may do | high | there: `Invocation::attended`, `soulshale.commands` 1.17, since beta.41. `From::of` in `commands/mod.rs` asks it |
| **G21** | `Invocation` of the SDK does not hand on `Sender::answer` of the ABI, with which a plugin knows a remote line in the command itself and answers it later | answers of our commands reach an RCON client; the event is not needed to refuse a remote line | middle | text ready |
| **G22** | searching structures and biomes from any thread, or in parts | `worlds.find` without holding up a tick | middle | there: `World::locate_structure` and `locate_biome`, `soulshale.worlds` 1.29, since beta.41. While a plugin listens to such searches they still run in the tick |
| **G23** | why `set_block_with_data` answers `false` | `world.put-block` and its undo | low | there: the place in the data is ignored, and anything else wrong is an error that names it, since beta.41 |
| **G24** | reading and setting where a player comes back to life | `players.spawn-point` | middle | there: `respawn_point`, `soulshale.players` 1.34, since beta.41 |
| **G25** | the signature of a chat message in its event, which `Players.delete_chat` needs | `chat.delete` | low | there: `soulshale.events` 1.93, since beta.41 |
| **G27** | check a data pack without switching it on, start-only registries included; switch and reload by a call whose caller hears how it ended | `datapacks.write` for dimensions, biomes and the like | middle | there: `check_packs`, `begin_check_packs` and `reload_packs`, `soulshale.data` 1.15, with `event::ResourcesReloadFinish`, `soulshale.events` 1.104, since beta.42 |
| **G28** | a place in the order for `PackChange::Enable`, as `/datapack enable … before` has it | `datapacks.switch` with `before`, and the way back of one switched off, which run `/datapack` and take the next end of a command for theirs | low | text ready |

Events to agents (MC12) needed nothing new. What came with (b) are the lines of the log, `log.warned` and `log.written` (R99).

## 17. Risks

| Risk | What we do |
|---|---|
| Somebody gives everything to an agent that reads the chat | separate levels, free commands off by default, questions, `after-foreign-text`, a warning at the place where it is decided; it remains possible, and we say so |
| An agent builds over somebody's house, because protection only knows players | specification 15: owned places are left out or a person is asked; until MC11 the area of the key |
| MCP changes again (it became stateless only this year) | own translators of a few hundred lines, conformance suite before each release |
| A hole in our own HTTP part | few features, key before body, fuzzing, local by default, review; exchange possible |
| Models choose badly among so many functions | V6 before building broadly; tasks before each release |
| Questions for a yes annoy, people switch them off | only for real dangers; measured in 20.4; "for one hour" |
| (a) comes late or differently | it came as asked for |
| The functions of other plugins are badly described | budgets, a check with a clear message, a guide with good examples |
| Effort beside SoulEdit, SoulGuard, SoulPlots | the trial is small and ends with a decision |
