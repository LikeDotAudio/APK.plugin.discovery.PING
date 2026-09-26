# APK:plugin:PING

ICMP echo sweep — "hello, are you there?" to every address on the bench, one container.

| | |
|---|---|
| **Recipe** | `Docker/docker-compose.yml` — no Dockerfile: it runs a binary from the shared plugin image built by `APK:discovery` |
| **Source** | `SRC/` — bin `apk-ping`, bus token `ping`; built by the shared plugin image |
| **Profile** | `discovery` |
| **Capability** | `NET_RAW`, for the raw ICMP socket and the ARP who-has only |
| **Talks to** | the broker, and every local address with an echo and an ARP who-has a minute |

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
APK.audio/System/Protocols/ping/Device/{ip}   ← one JSON document per host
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
behind a router, with no MAC to read, is keyed by its address.

## Where it shows up

* **Discovery Engine status page, Devices tab** — the engine reads these
  documents back (`ENGINE/src/ping.rs`) and adds a `ping` service to the
  device's row, or makes a row for a box nothing else has heard of.
* **Discovered → Other → ping** — the orchestrator's mirror, one row per host.

## Why raw

Linux offers an unprivileged ICMP socket only to groups in
`net.ipv4.ping_group_range`, and this bench ships `1 0` — nobody. So the binary
carries `cap_net_raw` as a file capability (discovery's Dockerfile) and compose
keeps it in the bounding set with `cap_add: [NET_RAW]`. Either half alone fails,
and the agent says so on `APK.audio/System/Protocols/ping/Agent/…`.

`lib.rs::nothing_this_agent_publishes_is_kept` enforces the publishing rule at
the source: one publish call in the crate, and it is `say`.

---

*© 2026 — Written & Maintained by Anthony P. Kuzub. MIT Licence.*
