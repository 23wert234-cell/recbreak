# 14 — Servers

Crates: `ufg_server`, binaries `ufg-server`, `ufg-master`. Tasks: `SRV-*`.

## 14.1 Dedicated server

`ufg-server --config server.ron`. Every config key has a command line flag of the same name that overrides it.

| Key | Type | Default |
|---|---|---|
| `name` | text, 1–48 bytes | `Recbreak Server` |
| `bind` | address | `0.0.0.0:27500` |
| `public_addr` | address, optional | none; required for `auth = Master` behind NAT |
| `auth` | `Open`, `Master` | `Open` |
| `master_url` | HTTPS URL | build constant (14.4) |
| `password` | text, optional | none |
| `admin_password` | text, optional | none = admin commands disabled |
| `max_players` | 1–16 | 16; 4 for Zombies |
| `bot_fill` | 0–16 | mode default |
| `bot_level` | Recruit, Regular, Veteran, Elite, Mixed | Regular |
| `rotation` | list of (mode, map) | `(tdm, depot), (bomb, tower), (ffa, depot), (gun, tower), (bomb, depot), (tdm, tower)` |
| `ban_file` | path | `bans.ron` |
| `lan` | bool | true |

| Item | Decision |
|---|---|
| Output | `tracing` to standard output, one JSON object per line with `--json` |
| Signals | SIGINT, SIGTERM, Ctrl+C: tell clients, disconnect, exit within 2 s, exit code 0 |
| Overload | If the average tick exceeds 12 ms for 5 s: log a warning with the time per `SimSet` |
| Container | `Dockerfile` with a two-stage build; final image `debian:trixie-slim`, non-root user, port 27500–27501/udp |

## 14.2 Admin

A client sends `Admin("login <password>")`; after 3 wrong attempts it is disconnected. Commands: `kick <slot>`, `ban <slot> <minutes, 0 = forever>`, `unban <address>`, `map <mode> <map>`, `next`, `restart`, `bots <n>`, `level <name>`, `say <text>`, `status`. On hosted and offline games the host is admin without a password. Bans are by IP address.

## 14.3 Query protocol

A second UDP socket on game port + 1.

| Packet | Bytes |
|---|---|
| Request | `UFGQ`, protocol ID `u64`, nonce `u64`, padding with zeros to 512 bytes |
| Reply | `UFGR`, nonce `u64`, then `postcard(ServerInfo)`, at most 400 bytes |

`ServerInfo { name, mode, map, humans, bots, max_players, password: bool, auth, protocol_id, port }`.

- The reply is always smaller than the request. At most 5 replies per second per address, 200 in total.
- Ping in the server list = median of 3 queries.
- LAN: the client sends the request to `255.255.255.255:27501` every 2 s while the LAN tab is open. Servers with `lan = true` answer.

## 14.4 Master server

`ufg-master --bind 127.0.0.1:8080`. HTTP with JSON; HTTPS is provided by a reverse proxy (Caddy) on the same machine. State is in memory only.

The client and server take the master URL from the build-time environment variable `UFG_MASTER_URL`. If it is empty, the Internet tab is hidden and `auth = Master` is rejected at start.

| Endpoint | Body | Reply | Rule |
|---|---|---|---|
| `POST /v1/servers` | `ServerInfo`, `public_addr` optional | `id`, `secret`, `private_key` (32 bytes), `interval_s` 30 | The master sends a query (14.3) to the address; no valid reply within 3 s: 422 |
| `PUT /v1/servers/{id}` | `secret`, `ServerInfo` | 204 | Heartbeat every 30 s; removed after 90 s without one |
| `DELETE /v1/servers/{id}` | `secret` | 204 | On shutdown |
| `GET /v1/servers?protocol=<id>` | — | List of `id`, address, `ServerInfo` | Cached for 5 s, at most 500 entries |
| `POST /v1/servers/{id}/token` | — | netcode connect token (Base64), expires after 30 s | `client_id` = random `u64` |
| `GET /v1/health` | — | 200 | |

| Limit per IP address | Value |
|---|---|
| Token requests | 10 per minute |
| List requests | 30 per minute |
| Registrations | 20 per hour, at most 10 active servers |
| Request body | 4 KiB |

## 14.5 Authentication modes

| Mode | Private key | How a client gets a token |
|---|---|---|
| `Open` | 32 zero bytes | Built locally with `Authentication::Manual` |
| `Master` | From the registration reply | From the master, `Authentication::Token` |

Netcode server settings: `Open` uses `server_addr_check = false`. `Master` uses `server_addr_check = true` with `public_addr` in `additional_expected_addresses`.

Offline and hosted games use `Open`. The password check is part of `JoinRequest` in both modes.

## 14.6 Privacy

- The master stores no player data. IP addresses are kept only in memory for rate limits, at most 1 hour.
- The client sends no telemetry. Crash files stay on the computer.
