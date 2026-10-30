# Principles PLUGIN.PING keeps

Each rule is pointed at the code that keeps it; where the code bends one, it says so. Ecosystem
rules live in the root: [Doctrine](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Doctrine/readme.Doctrine.md),
[Dockers](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Dockers/readme.Dockers.md).

← [Philosophy](INDEX.md) · [Repo README](../../README.md)

| Principle | Kept by |
|---|---|
| **Ask, do not wait to be told.** Every other hunter hears announcements; this one asks the silent boxes. | [`lib.rs`](../../SRC/src/lib.rs) header; `run_ping_agent`, `lib.rs:135`. |
| **Ask as little as possible.** One ICMP echo and one ARP who-has; no port opened, no service queried (`*IDN?` stays VISA's). Retries go only to a host alive last sweep. | `ask`, `lib.rs:217`; `pending_for_round`, `lib.rs:254`; `ROUNDS`, `lib.rs:72`; [`icmp.rs`](../../SRC/src/icmp.rs). |
| **ARP is proof of presence on a segment**; the kernel's neighbour table is not (its entries outlive their owner). | [`arp.rs`](../../SRC/src/arp.rs); `answered`, `lib.rs:93`. |
| **Unreachable is dead; nothing is kept.** QoS 0, retain clear, restated every 30 s; two silent sweeps (120 s) and a host is dropped — inside the five-minute trust window. | `say`, `lib.rs:119`; `RESTATE`, `lib.rs:75`; `MISSES_TO_GONE`, `lib.rs:78`; test `nothing_this_agent_publishes_is_kept`, `lib.rs:535`. |
| **Identity is the MAC, never the IP.** Presence keys on the MAC wherever ARP gave one; only a host behind a router is keyed by address. | `sighting_for`, `lib.rs:410`. |
| **Quiet is not change.** `rtt_ms` and `answered` are carried but excluded from the change comparison. | the document comparison, `lib.rs:113`. |
| **Never touch our own plumbing.** `docker*`, `br-*`, `veth*`, `virbr*`, `cni*`, `flannel*`, `vxlan*`, `kube*` are never swept; wide subnets narrow to the host's /24. | `is_plumbing`, [`sweep.rs:38`](../../SRC/src/sweep.rs); `WIDEST_PREFIX`, `sweep.rs:23`. |
| **A missing capability is a stated state, not a crash.** Without `CAP_NET_RAW` the agent restates `unavailable` with the reason every 30 s and never returns into a restart loop. | the `IcmpSocket::open` arm, `lib.rs:151-162`. |
| **Least privilege, named.** `NET_RAW` only, for the raw ICMP socket and the AF_PACKET ARP who-has. | `cap_add: [NET_RAW]` in [`Docker/docker-compose.yml`](../../Docker/docker-compose.yml); `setcap cap_net_raw+eip /usr/local/bin/apk-ping` in `DISCOVERY.Engine/Docker/Dockerfile`. |

## Where the code bends a rule

* **Tunables live in code, not `config.ini`.** `SWEEP_INTERVAL`, `SEND_GAP`, `REPLY_WINDOW`, `ROUNDS`,
  `RESTATE`, `MISSES_TO_GONE`, `MAX_TARGETS` (`lib.rs:53-81`) and `WIDEST_PREFIX` are constants; only
  `enabled` and the presence keys are in [`SRC/config.ini`](../../SRC/config.ini).
* Reverse DNS asks a resolver about each answering host — a third question, though not one the host answers.
