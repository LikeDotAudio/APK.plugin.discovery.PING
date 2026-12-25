# APK:plugin:PING

**Documentation:** [Manual](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/MANUAL.md) · [Contracts](Documentation/%F0%9F%A4%9DStandards%20and%20Protocols/CONTRACTS.md) · [Character](Documentation/%F0%9F%8F%9BPhilosophy/CHARACTER.md) · [Development ideas](Documentation/%F0%9F%92%A1Notes%20and%20Ideas/DEVELOPMENT-IDEAS.md)

ICMP echo sweep — "hello, are you there?" to every address on the bench, one container.

**Wiki:** [Documentation/README.md](Documentation/README.md) — principles, architecture, delivery.

| | |
|---|---|
| **Recipe** | `Docker/docker-compose.yml` — no Dockerfile: it runs a binary from the shared plugin image built by `PODS/POD.THICK/DISCOVERY.Engine/Docker/Dockerfile`, extending `plugin-host` in `DISCOVERY.Engine/Docker/plugin-base.yml` |
| **Source** | `SRC/` (this repository — https://github.com/LikeDotAudio/APK.plugin.discovery.PING.git) — crate `apkaudio-ping`, a member of the `DISCOVERY.Engine/SRC` workspace; bin `apk-ping` (`apk_plugin_runner::main!(token = "ping", run = [run_ping_agent])`) |
| **Container** | `Plugin-PING`, command `apk-ping` |
| **Profile** | `discovery` |
| **Network** | host |
| **Capability** | `NET_RAW` — `cap_add` in compose plus the `cap_net_raw+eip` file capability in the Dockerfile — for the raw ICMP socket (`src/icmp.rs`) and the ARP who-has (`src/arp.rs`, AF_PACKET) only |
| **Talks to** | the broker, and every local address with an echo and an ARP who-has a minute |
| **Bus token** | `ping` |

## Why it exists

Every other discovery plugin hears only what **announces** itself — mDNS names,
PTP clocks, SAP sessions, Dante, AVDECC. A box that says nothing (a GPIB
gateway, a switch, a laptop, an instrument between announcements) was invisible
until something happened to talk to it. This one asks.

## What it does, and all it does

Once a minute, one ICMP echo to:

* every address on each subnet this host sits on — a subnet wider than /22 is
  narrowed to the host's own /24, so a sweep stays a few hundred hellos;
* every complete neighbour in the ARP table, even outside those subnets —
  something this host already exchanged frames with is connected by definition.

Container plumbing (`docker0`, `br-*`, `veth*`, …) is never swept. Echoes are
paced at 100 a second.

**Two hellos, three tries.** Beside each echo, an address on a local subnet
also gets an ARP *who-has*. An echo is easy to lose and easy to refuse — a
device on Wi-Fi power save answers about one echo in three, and some hosts
ignore ICMP outright — but nothing on an Ethernet segment can ignore ARP and
stay reachable, so an ARP reply proves the box is on the wire *now* (the
kernel's neighbour table does not: its entries stay "complete" for seconds after
their owner has gone). Each sweep runs up to three rounds; every round after the
first asks only a host that was alive last sweep and is still silent — the
power-save case the retries exist for. An address nobody has ever answered from
gets one echo and one ARP a sweep, not three of each (on this bench that is 234
of 252 addresses, and retrying them tripled the sweep's cost to learn nothing).
The document says which hello was
answered: `echo`, `arp`, or `echo+arp`.

**No port is opened and no service is asked anything** —
`*IDN?` stays the VISA hunter's job, and 5025 is never touched for liveness.

For each host that answers — and only those — it looks further without asking
the host anything more: the MAC from the ARP table (the echo just put it
there), the manufacturer behind that MAC, and the reverse-DNS name. A name
lands one sweep after the host first answers, so a slow resolver never stalls
a sweep.

## Topics

```
APK.audio/System/Protocols/ping/Device/{id}   ← one JSON document per host
{ ip, mac, vendor, hostname, interface, subnet, rtt_ms, answered,
  status, last_online, online_since, presence_topic }
```

**Nothing is kept.** QoS 0 with the retain flag clear, said when it changes and
restated every 30 s. `rtt_ms` and `answered` move sweep to sweep on a flaky
link, so they are carried but do not count as a change; `rtt_ms` is `null` for
a host that answered ARP alone. A host silent for **two sweeps in a row** is
dropped: it stops being said, and its presence goes inactive — inside the bench's five-minute trust
window.

Presence is `Discovery/ping/{id}`, keyed on the **MAC** wherever ARP gave one:
the address is where a host is, not who it is, and DHCP moves it. Only a host
behind a router, with no MAC to read, is keyed by its address. The bus row
uses the same identity: `{id}` above is the sighting's device id as one topic
level, so the row and its presence document name the same box, and the
runner links them (`{row}/presence_topic`, retained, unlinked when the host is
dropped). The address is the document's `ip` field. The sweep loop and each
sweep round call `apk_plugin_runner::tick()`, which arms the runner's stall
watchdog.

## Where it shows up

* **Discovery Engine** — `DISCOVERY.Engine/SRC/ENGINE/src/ping.rs` reads these
  documents back and adds a `ping` service to the device's row on the status
  page's Devices tab, or makes a row for a box nothing else has heard of; and
  `ENGINE/src/scanner/arp.rs` takes its candidates from them, which is why the
  engine no longer sends ARP of its own.
* **WEB.OsApi** — `PODS/POD.THIN/WEB.OsApi/SRC/bus_readings.py` reads them for
  the web server, which no longer pings anything itself.

## Why raw

Linux offers an unprivileged ICMP socket only to groups in
`net.ipv4.ping_group_range`, and this bench ships `1 0` — nobody. So the binary
carries `cap_net_raw` as a file capability (discovery's Dockerfile) and compose
keeps it in the bounding set with `cap_add: [NET_RAW]`. Either half alone fails,
and the agent says so on `APK.audio/System/Protocols/ping/Agent/…`.

`lib.rs::nothing_this_agent_publishes_is_kept` enforces the publishing rule at
the source: one publish call in the crate, and it is `say`.

## Configuration

`SRC/config.ini`, `[ping]`: `enabled`, the two presence keys the runner
reads — `presence_protocols = ping`, `presence_inactive_after_s = 300` (the
agent says a host gone after two silent sweeps, 120 s; the clock is the
backstop) — and the sweep tunables, read by `Settings::from_ini` in
`src/lib.rs`: `sweep_interval_s` 60, `send_gap_ms` 10, `reply_window_ms` 2000,
`rounds` 3, `restate_s` 30, `misses_to_gone` 2, `max_targets` 4096,
`widest_prefix` 22. `APK_PLUGIN_CONFIG` names an override file; a key it
leaves out or writes wrong is named and the compiled-in value used.
The broker is `MQTT_HOST` / `MQTT_PORT` from the runner, which also publishes
the retained config at `APK.audio/System/Protocols/ping/config` and runs the
self test (`src/self_test.rs`).

## Build, run, test

```sh
# from PODS/POD.THICK/DISCOVERY.Engine/SRC
cargo test -p apkaudio-ping            # 17 tests (2026-10-30)

COMPOSE_PROFILES=discovery docker compose -f PODS/POD.THICK/PLUGINS/PLUGIN.PING/Docker/docker-compose.yml up -d --build
```

`apk-ping` takes no arguments, and run outside the image it has no
`cap_net_raw` — it reports `unavailable` on `Agent/state` and sweeps nothing.

## Philosophy

- **Ask, don't wait to be told.** Every other hunter hears announcements; this
  one asks the silent boxes (`src/lib.rs` header).
- **Ask as little as possible.** One echo and one ARP who-has; no port opened,
  no service queried, `*IDN?` left to VISA (`src/lib.rs`, `src/icmp.rs`).
  Retries go only to a host that was alive last sweep (`rounds`).
- **ARP is the proof of presence on a segment**, because nothing on Ethernet can
  ignore it and stay reachable; the kernel's neighbour table is not proof
  (`src/arp.rs`, `answered`).
- **Unreachable is dead; nothing is kept.** QoS 0, retain clear, restated
  every 30 s; two silent sweeps and a host is gone — inside the five-minute
  trust window (`say`, `misses_to_gone`, `nothing_this_agent_publishes_is_kept`).
- **Identity is the MAC, never the IP.** Presence keys on the MAC wherever ARP
  gave one (`src/lib.rs`, `Sighting`).
- **Quiet is not change.** `rtt_ms` and `answered` are carried but do not count
  as a change (`src/lib.rs`, the body is compared without them).
- **Never touch our own plumbing.** `docker*`, `br-*`, `veth*`, `virbr*`,
  `cni*`, `flannel*`, `vxlan*`, `kube*` are never swept (`sweep::is_plumbing`).
- **Least privilege, named.** One capability, for two stated reasons (compose,
  Dockerfile); a missing one is a published state, not a crash.

---

*© 2026 — Written & Maintained by Anthony P. Kuzub. MIT Licence.*

<!-- wiki:smoke -->
**Smoke test** — ✅ PASS 2/2 since 2026-10-30 12:51 EDT — [results](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/SMOKE.md)
<!-- /wiki:smoke -->
