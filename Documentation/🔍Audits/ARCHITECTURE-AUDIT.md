# 🔍 Architecture audit — PLUGIN.PING (2026-10-30)

Audited against the APK.audio multi-repo architecture standard: coupling, boundaries, duplication, contracts.
← [Audits](INDEX.md) · Improvements: [🛣Roadmap/IMPROVEMENTS.md](../%F0%9F%9B%A3Roadmap/IMPROVEMENTS.md)

## Bounded context
Active liveness discovery: an ICMP echo + ARP who-has sweep of every local subnet once a minute, publishing who answered. Rust crate `apkaudio-ping` (~1,330 lines: `lib.rs`, `icmp.rs`, `arp.rs`, `sweep.rs`, `self_test.rs`), container `Plugin-PING` (host network, `NET_RAW`). Sampled: all of `SRC/`, `Docker/docker-compose.yml`, `.github/workflows/ci.yml`.

## Context map
| Talks to | How (topic / endpoint / file / import) | Relationship |
|---|---|---|
| Broker | publishes `APK.audio/System/Protocols/ping/Device/{id}` (QoS 0, not retained; `{id}` = the device id, the MAC wherever ARP gave one; shape pinned by `SRC/vectors/device_document.json`) and presence `APK.audio/Discovery/ping/{deviceId}` | Published Language |
| APK.plugin.SDK (`apk-plugin-runner`, `apkaudio-contracts`, tag `sdk-v0.5`) | `main!` entry, `session::Session` (the one MQTT client), `unkept::{say,restate,publications_of}`, presence, device_publish `Sighting`, topic sanitising | Conformist |
| LIB.MAC_LOOKUP | git dep `rev = 7ba39dd…` — vendor names and the typed `Mac` | Customer–Supplier |
| DISCOVERY.Engine | `extends: ../../../DISCOVERY.Engine/Docker/plugin-base.yml` (image, caps, volumes, healthcheck); the engine takes sweep candidates from PING | Customer–Supplier (shared base) |
| Volumes `apk-audio-logs`, `apk-audio-mac-lookup-cache` | `include:` of the engine's `Docker/plugin-volumes.yml` (declared once) | Shared mutable state (one declaration) |
| Host | `/proc/net/arp`, `/sys/class/net/*`, raw sockets | Infrastructure |

## Scorecard
| Category | Score (0–3) | Finding |
|---|---|---|
| Coupling & Cohesion | 3 | Talks only over the bus; the compose `extends` of plugin-base.yml is the house plugin pattern (kept by design) and the shared volumes come from the engine's `plugin-volumes.yml` include instead of a copy. |
| Boundary Integrity | 3 | The MQTT client is the runner's `Session`; every statement goes through `unkept::say`/`restate`; the `Device/{id}` row is keyed by device id with `ip` a field. |
| Duplication Control | 3 | MACs through LIB.MAC_LOOKUP's `Mac`; agent state through `unkept::publications_of`. The Python ARP parser in DATA.PI is that repo's (handoff filed). |
| Testing & Contracts | 3 | 20 unit tests incl. `the_device_document_meets_the_shared_vector` against `SRC/vectors/device_document.json`, the vector DISCOVERY.Engine is asked to run too. |
| Change management | 2 | CI pinned to `plugin-ci.yml@sdk-v0.5`; the document carries `schema_version`. LIB.MAC_LOOKUP is still pinned by `rev` (no tag published yet — needs owner). |

Score key: 3 meets the standard · 2 minor gaps · 1 significant gaps · 0 absent / violated.

## Findings
1. **Good — tunables in `config.ini`, every key required.** `SRC/config.ini` documents each sweep knob and the trust-window invariant (`sweep_interval_s × misses_to_gone < 300`); no topic keys that nothing reads.
2. **Good — identity is the MAC.** `sighting_for` (`SRC/src/lib.rs`) keys presence and the `Device/{id}` row on the MAC and only falls back to the IP for a routed host with no ARP entry; the tests `identity_is_the_mac_not_the_address` and `a_host_is_one_topic_keyed_by_its_identity` pin it, and a new MAC at an old IP retires the old presence.
3. **Good — smoke is real.** `Documentation/🧩Manual and Artifacts/SMOKE.md` checks the container is running and healthy, not just pushed.
4. **Open — LIB.MAC_LOOKUP pinned by rev.** `SRC/Cargo.toml` takes `apkaudio-maclookup` by `rev = 7ba39dd…`; the typed `Mac` it now uses resolves through the engine `[patch]` in the monorepo. Needs owner: push LIB.MAC_LOOKUP and publish `maclookup-v0.2.0`, then repin by tag (a standalone build needs that repin).
