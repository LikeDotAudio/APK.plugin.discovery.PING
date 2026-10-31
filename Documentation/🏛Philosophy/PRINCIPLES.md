# Principles PLUGIN.PING keeps

Each rule is pointed at the code that keeps it; where the code bends one, it says so. Ecosystem
rules live in the root: [Doctrine](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Doctrine/readme.Doctrine.md),
[Dockers](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Dockers/readme.Dockers.md).

← [Philosophy](INDEX.md) · [Repo README](../../README.md)

| Principle | Kept by |
|---|---|
| **Ask, do not wait to be told.** Every other hunter hears announcements; this one asks the silent boxes. | [`lib.rs`](../../SRC/src/lib.rs) header; `run_ping_agent`, `lib.rs:199`. |
| **Ask as little as possible.** One ICMP echo and one ARP who-has; no port opened, no service queried (`*IDN?` stays VISA's). Retries go only to a host alive last sweep. | `ask`, `lib.rs:282`; `pending_for_round`, `lib.rs:320`; `rounds` in `config.ini`, `Settings::rounds`, `lib.rs:80`; [`icmp.rs`](../../SRC/src/icmp.rs). |
| **ARP is proof of presence on a segment**; the kernel's neighbour table is not (its entries outlive their owner). | [`arp.rs`](../../SRC/src/arp.rs); `answered`, `lib.rs:157`. |
| **Unreachable is dead; nothing is kept.** QoS 0, retain clear, restated every 30 s; two silent sweeps (120 s) and a host is dropped — inside the five-minute trust window. | the runner's `unkept::say`/`restate`; `restate_s` and `misses_to_gone` in `config.ini` (`Settings`, `lib.rs:82-84`); test `nothing_this_agent_publishes_is_kept` (no `.publish(` in the crate). |
| **Identity is the MAC, never the IP.** Presence and the `Device/{id}` bus row both key on the MAC wherever ARP gave one; only a host behind a router is keyed by address. | `sighting_for`, `device_topic`. The row is a LOCATION VIEW: `ip` is where the box answered this sweep, identity lives in the linked presence document. Shape pinned by `SRC/vectors/device_document.json` (`schema_version`). |
| **Quiet is not change.** `rtt_ms` and `answered` are carried but excluded from the change comparison. | the document comparison, `lib.rs:431`. |
| **Never touch our own plumbing.** `docker*`, `br-*`, `veth*`, `virbr*`, `cni*`, `flannel*`, `vxlan*`, `kube*` are never swept; wide subnets narrow to the host's /24. | `is_plumbing`, [`sweep.rs:35`](../../SRC/src/sweep.rs); `widest_prefix` in `config.ini`, read into `Settings`, `lib.rs:90`. |
| **A missing capability is a stated state, not a crash.** Without `CAP_NET_RAW` the agent restates `unavailable` with the reason every 30 s and never returns into a restart loop. | the `IcmpSocket::open` arm, `lib.rs:216-228`. |
| **Tunables live in `config.ini`.** Every sweep tunable (`sweep_interval_s`, `send_gap_ms`, `reply_window_ms`, `rounds`, `restate_s`, `misses_to_gone`, `max_targets`, `widest_prefix`) is a `[ping]` key; a bad override is named and the compiled-in value used. | [`SRC/config.ini`](../../SRC/config.ini); `Settings::from_ini`, `lib.rs:96`; tests `the_compiled_in_config_declares_every_tunable_at_its_documented_value`, `a_missing_or_wrong_tunable_is_named_not_guessed`. |
| **Least privilege, named.** `NET_RAW` only, for the raw ICMP socket and the AF_PACKET ARP who-has. | `cap_add: [NET_RAW]` in [`Docker/docker-compose.yml`](../../Docker/docker-compose.yml); `setcap cap_net_raw+eip /usr/local/bin/apk-ping` in `DISCOVERY.Engine/Docker/Dockerfile`. |

| **One base service, one volume declaration.** The compose `extends:` of `DISCOVERY.Engine/Docker/plugin-base.yml` is deliberate — the house plugin pattern: image, capability floor, broker env and healthcheck are said once for every plugin. The shared volumes come from the engine's `plugin-volumes.yml` by `include:`, never copied. | [`Docker/docker-compose.yml`](../../Docker/docker-compose.yml). |

## Where the code bends a rule

* Reverse DNS asks a resolver about each answering host — a third question, though not one the host answers.
