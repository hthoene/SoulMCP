# Connecting from another machine

SoulMCP listens on `127.0.0.1:25590`, which only programs on the same machine reach. For an agent that runs elsewhere there are four ways. Take the first one that fits:

| Way | Fits | To set up on the server |
|---|---|---|
| [SSH tunnel](#ssh-tunnel) | you can log in to the server with SSH | nothing |
| [Private network](#private-network) | several people or machines | WireGuard, Tailscale or the like |
| [Reverse proxy](#reverse-proxy) | there is a web server already, or a client in the browser needs port 443 | a site |
| [Certificate in SoulMCP](#certificate-in-soulmcp) | none of these | a name, a certificate and an open port |

Whoever has the key of an agent can do what the agent may do. That is why SoulMCP refuses to listen on an address other machines reach as long as nothing is encrypted there.

Settings are in `plugins/soulmcp/config.toml`; `/soulmcp reload` reads them again. `/soulmcp` says whether agents can connect, at which address, and if not, why.

Strangers cannot lock your agents out: a right key opens whatever others try, and a connection that shows no key gives way to a new one. `listen.strangers` and `listen.tls.handshakes-a-second` say how much one address may have before that.

## SSH tunnel

On the machine of the agent:

```sh
ssh -N -L 25590:127.0.0.1:25590 you@server
```

As long as it runs, the agent connects to `http://127.0.0.1:25590/mcp`, exactly as `/soulmcp key create` prints it. SSH encrypts, and no port is open to strangers.

## Private network

SoulMCP listens on the address the server has in that network. The network encrypts, so say that this is fine:

```toml
[listen]
address = "10.8.0.1"
allow-plain = true
```

Not `0.0.0.0`: that would open the port to the internet, too, without encryption.

## Reverse proxy

The proxy has the certificate, and SoulMCP stays on `127.0.0.1`. It has to know the proxy, or else it would take all agents for programs of this machine:

```toml
[listen]
trusted-proxies = ["127.0.0.1"]
```

The proxy has to send the header **`X-Forwarded-For`** with the address of the agent. Caddy and cloudflared do so by themselves, nginx only with the line below. `Forwarded` alone is not enough. SoulMCP needs the address for the lockout after wrong keys and for keys that only count from some addresses.

- **403, "SoulMCP does not know it":** a proxy on this machine sends the header, but is not in `trusted-proxies`. The message names the address to enter; it can be `::1`.
- **A proxy on another machine or in another container** gets no such message. Enter the address SoulMCP sees it under: without it, all agents share the address of the proxy.
- **A proxy that sends neither header** cannot be told from a program on this machine: nobody is locked out then, and all agents have the address of the proxy.

For Caddy, which fetches and renews the certificate itself:

```text
mcp.example.com {
    reverse_proxy 127.0.0.1:25590
}
```

For nginx, within a `server` that has a certificate:

```nginx
location = /mcp {
    proxy_pass http://127.0.0.1:25590;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
}
```

The agent connects to `https://mcp.example.com/mcp`. Put that in place of the address `/soulmcp key create` prints.

## Certificate in SoulMCP

```toml
[listen]
address = "0.0.0.0"

[listen.tls]
certificate = "tls/fullchain.pem"
key = "tls/privkey.pem"
```

- Both files are PEM. The certificate of the server comes first, then its chain. The key has no password, and is RSA, P-256, P-384 or Ed25519.
- A path that is not a full one begins at `plugins/soulmcp/`.
- Open the port 25590 in the firewall, for the addresses of your agents only if you can.
- `/soulmcp key create` prints an address with the name in the certificate. `YOUR-SERVER` in it means that the certificate does not say the name, for example since it is for `*.example.com`: put yours there.
- TLS 1.3 and 1.2 are spoken. A request without encryption is refused.

### With certbot

Only root can read the files in `/etc/letsencrypt`, and the server should not run as root. So a hook copies them whenever certbot has a new certificate. As `/etc/letsencrypt/renewal-hooks/deploy/soulmcp`, executable, with your name, folder and user:

```sh
#!/bin/sh
set -e
[ "$RENEWED_LINEAGE" = /etc/letsencrypt/live/mc.example.com ] || exit 0
to=/srv/minecraft/plugins/soulmcp/tls
install -d -o minecraft -m 700 "$to"
install -o minecraft -m 644 "$RENEWED_LINEAGE/fullchain.pem" "$to/fullchain.pem"
install -o minecraft -m 600 "$RENEWED_LINEAGE/privkey.pem" "$to/privkey.pem"
```

Run it once by hand for the certificate you have:

```sh
sudo RENEWED_LINEAGE=/etc/letsencrypt/live/mc.example.com /etc/letsencrypt/renewal-hooks/deploy/soulmcp
```

### When the certificate is renewed

SoulMCP looks at both files once a second and takes a new pair as soon as they have stopped changing. Nothing is restarted, and open connections go on. The console says `the new certificate is in use`.

A new pair that is damaged, or whose key does not belong to it, is not used: the old one stays, and the console and `/soulmcp` say why. The server only looks at the files, not at the calendar. If they are never replaced, the certificate runs out one day, and agents refuse to connect.

If SoulMCP could not begin at all because of the files, mend them and type `/soulmcp reload`.

### When the agent does not trust it

The program of the agent checks the certificate, not SoulMCP. If it does not trust it, it ends the connection before it sends the key, and reports an error about the certificate. SoulMCP does not see a request then, and has nothing in its log. The usual reasons:

| Reason | What helps |
|---|---|
| The agent connects to an IP address or another name than the one in the certificate | the address `/soulmcp key create` prints |
| The chain is missing | `fullchain.pem` instead of `cert.pem` |
| It has run out | renew it, and look whether the hook copies it |
| It is from an authority of your own | make the authority known on the machine of the agent, see below |

What the programs say then, and what makes the authority known to them. We have tried this with Claude Code 2.1.358 and Codex 0.166.0 on Linux:

| | Claude Code | Codex |
|---|---|---|
| It says | `Failed to connect — SELF_SIGNED_CERT_IN_CHAIN` in `claude mcp list` | `MCP startup failed: … error sending request for url`, without the word certificate |
| The certificate store of the system | works | works |
| A variable with the file of the authority | `NODE_EXTRA_CA_CERTS=/path/ca.crt` | `CODEX_CA_CERTIFICATE=/path/ca.crt` |
| A certificate that has signed itself, named in that variable | works | is refused |

The store of the system is the best place. On Debian and Ubuntu copy the file as `/usr/local/share/ca-certificates/my-server.crt` and run `sudo update-ca-certificates`. The variable has to be set where the program is started. Make a small authority and with it a certificate for the server, not one that has signed itself.

Never switch the check off in the program of the agent. Anybody on the way could pretend to be your server then, and would get the key.
