# PLUGIN.PING contracts

← [Standards and Protocols](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

Every contract that this code keeps.

## MQTT topics

| Topic | Direction | Retained | Payload | Kept by |
|---|---|---|---|---|
| `APK.audio/System/Protocols/ping/Device/{id}` | publish | no (QoS 0) | one JSON document for each host | `SRC/src/lib.rs:193`, `DISCOVERY.Engine/SRC/RUNNER/src/unkept.rs:41` |
| `APK.audio/System/Protocols/ping/Agent/…` | publish | no | agent state, restated | `SRC/src/lib.rs:236` |

The plugin subscribes to no topic of its own.

## Device document (`schema_version` 2)

Fields: `schema_version`, `ip`, `mac`, `vendor`, `hostname`, `interface`, `subnet`, `rtt_ms`, `answered`, `status` (`online`), `last_online`, `online_since`, `presence_topic`. Kept by `SRC/src/lib.rs:505`. The version changes when a key is renamed, removed or changes meaning (`SRC/src/lib.rs`, `SRC/src/lib.rs:497`). The shape is pinned by `SRC/vectors/device_document.json`, which the Discovery Engine also runs.

`rtt_ms` and `answered` do not count as a change (`SRC/src/lib.rs:445`).

## Timing and tunables (`config.ini`, `[ping]`)

| Key | Default | Range | Kept by |
|---|---|---|---|
| `sweep_interval_s` | 60 | 1 to 3600 | `SRC/src/lib.rs:121` |
| `send_gap_ms` | 10 | 0 to 1000 | `SRC/src/lib.rs:122` |
| `reply_window_ms` | 2000 | 0 to 60000 | `SRC/src/lib.rs:123` |
| `rounds` | 3 | 1 to 16 | `SRC/src/lib.rs:124` |
| `restate_s` | 30 | 1 to 3600 | `SRC/src/lib.rs:125` |
| `misses_to_gone` | 2 | 1 to 100 | `SRC/src/lib.rs:126` |
| `max_targets` | 4096 | `rounds` × `max_targets` at most 65536 | `SRC/src/lib.rs:131` |
| `widest_prefix` | 22 | 8 to 30 | `SRC/src/lib.rs:128` |
| `presence_protocols`, `presence_inactive_after_s` | `ping`, 300 | | `SRC/config.ini` |

## External protocols

- ICMP echo (RFC 792), raw socket, payload `APK.audio hello?` (`SRC/src/icmp.rs:24`).
- ARP who-has over `AF_PACKET` (`SRC/src/arp.rs:3`).

## Exported API

`apkaudio-ping` exports `run_ping_agent`, `Settings`, `CONFIG_INI`, `DEVICE_DOCUMENT_SCHEMA` and the modules `arp`, `icmp`, `sweep`.

## Shared runner contracts

The binary is built on `apk-plugin-runner` (the `APK.plugin.SDK` repository). The runner keeps these contracts for this module. The file paths are those of the monorepo engine tree.

| Contract | Value | Kept by |
|---|---|---|
| Broker | `MQTT_HOST`, `MQTT_PORT`, `APK_MQTT_USERNAME`, `APK_MQTT_PASSWORD` | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:338`, `DISCOVERY.Engine/SRC/RUNNER/src/session.rs:27` |
| Config, retained | `APK.audio/System/Protocols/ping/config` (`config.ini` as JSON), `/status` = `online`, `/host` on a broker that the bench owns | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:181` |
| Last will, retained | `APK.audio/System/Protocols/ping/incoming/state` = `unavailable` | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:36` |
| Tick | `APK.audio/System/Protocols/ping/incoming/telemetry` with `uptime_s`, `pid`, `last_tick_age_s` | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:68` |
| API description, retained | `APK.audio/System/Protocols/ping/incoming/api`; `APK.audio/System/Protocols/ping/outgoing/api_get` asks for it again | `DISCOVERY.Engine/SRC/RUNNER/src/api.rs:5` |
| Self test | `APK.audio/System/Protocols/ping/outgoing/selftest` and `/outgoing/selftest_run`; the result comes back in `incoming/` | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:337` |
| Config override | `APK_PLUGIN_CONFIG` = a `config.ini` file that replaces the compiled-in one | `DISCOVERY.Engine/SRC/RUNNER/src/group.rs:34` |
| Watchdog and stop | `APK_PLUGIN_STALL_SECS` (default 120), `APK_PLUGIN_DRAIN_SECS` (default 8), `APK_POD` | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:370` |
| Command line | no argument runs the agent; `--help` and `--version` print and exit | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:365` |
| Disable | `enabled = false`: the process idles and reports "disabled in config" | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:434` |
| Loopback telemetry | `GET /status` and `GET /telemetry` on `127.0.0.1:8209`; `APK_TELEMETRY_PORT` moves it, `0` turns it off | `agent.toml` `[telemetry]`, `DISCOVERY.Engine/SRC/RUNNER/src/loopback.rs:53` |
| Presence, retained | `APK.audio/Discovery/…/{deviceId}`: the status of each device | `DISCOVERY.Engine/SRC/RUNNER/src/presence/mod.rs:3` |

## Sighting (presence record input)

| Field | Value | Kept by |
|---|---|---|
| source, key | `ping`, the MAC, else the address | `SRC/src/lib.rs:537` |
| class | `Network Host` | `SRC/src/lib.rs:538` |
| made_by | vendor, hostname (`-` if unknown) | `SRC/src/lib.rs:539` |
| status, notes | `Discovered`, `answers ICMP echo at <ip>` | `SRC/src/lib.rs:540` |

A host that gets a MAC after it was keyed by address is retired under the old device id (`SRC/src/lib.rs:420`).

## Device document values

| Item | Contract | Kept by |
|---|---|---|
| `{id}` in the topic | the device id made safe for one topic level | `SRC/src/lib.rs:193` |
| `answered` | `echo`, `arp` or `echo+arp` | `SRC/src/lib.rs:164` |
| `rtt_ms` | milliseconds, two decimals, or `null` | `SRC/src/lib.rs:522` |
| `presence_topic` | the presence record topic, or `null` | `SRC/src/lib.rs:529` |
| Vector types | required and optional keys with JSON types | `SRC/vectors/device_document.json` |

## Host interfaces read

| Source | Use | Kept by |
|---|---|---|
| `/proc/net/arp` | entries with flag `0x2` and a non-zero MAC | `SRC/src/sweep.rs:94` |
| `/sys/class/net/{name}/ifindex`, `address` | ARP link | `SRC/src/arp.rs:35` |
| reverse DNS (`getnameinfo`, `NI_NAMEREQD`) | `hostname` | `SRC/src/lib.rs:588` |
| IPv4 interface list | sweep plan. Interfaces named `lo`, `docker*`, `br-*`, `veth*`, `virbr*`, `cni*`, `flannel*`, `vxlan*`, `kube*` are skipped. A mask wider than `widest_prefix` is swept as `/24`; `/31` and `/32` are not swept | `SRC/src/sweep.rs:35`, `:44` |
| Capability `NET_RAW` | raw ICMP and `AF_PACKET` sockets; without it the agent says `unavailable` | `Docker/docker-compose.yml:50`, `SRC/src/lib.rs:214` |

Round 1 asks every target; later rounds ask only hosts already known (`SRC/src/lib.rs:323`).

## Container and build

| Item | Contract | Kept by |
|---|---|---|
| Compose | project `apk-audio`, service `ping`, container `Plugin-PING`, profile `discovery`, extends `plugin-host` | `Docker/docker-compose.yml` |
| Labels | `audio.apk.raise`, `audio.apk.serves`, `audio.apk.purpose` (with `.what`, `.why`) | `Docker/docker-compose.yml` |
| From `plugin-host` | host network, all capabilities dropped, read-only root, `/tmp` tmpfs, volumes `apk-audio-logs` on `/logs` and `apk-audio-mac-lookup-cache` on `/var/lib/apkaudio/mac`, healthcheck `apk-plugin-health` | `DISCOVERY.Engine/Docker/plugin-base.yml` |
| Environment from `plugin-host` | `MQTT_HOST` (from `APK_BAREMETAL_MQTT_HOST`, default `127.0.0.1`), `MQTT_PORT` (from `APK_BAREMETAL_MQTT_PORT`, default `1883`), `APK_MQTT_USERNAME`, `APK_MQTT_PASSWORD`, `APK_NODE`, `APK_IMAGE_REV` | `DISCOVERY.Engine/Docker/plugin-base.yml` |
| CI | reusable workflow `APK.plugin.SDK/.github/workflows/plugin-ci.yml@sdk-v2.5` | `.github/workflows/ci.yml` |

## Self-test checks

Names in the report, kept by `SRC/src/self_test.rs`: `landing_spots_build`, `config_section_still_names_this_module`, `an_echo_request_checksums`. The exported entry is `self_test_json(depth_word)`.

## Log lines and problem records (shared runner)

| Topic | Retained | Content | Kept by (engine tree) |
|---|---|---|---|
| `APK.audio/System/Log/ping/{level}` | no | contract `LogLine` | `DISCOVERY.Engine/SRC/RUNNER/src/report.rs:5`, `:273` |
| `APK.audio/System/Problems/ping/{key}` | yes, cleared when the fault ends | contract `ProblemRecord` | `DISCOVERY.Engine/SRC/RUNNER/src/report.rs:177`, `:185` |

## Audit coverage

Line-by-line contract audit. Blank lines, punctuation-only lines, comment lines, Rust `use` lines and `#[cfg(test)]` modules were filtered out before reading; their contents are not audited.

Read: `Docker/docker-compose.yml`, `.github/workflows/ci.yml`, `SRC/Cargo.toml`, `SRC/agent.toml`, `SRC/config.ini`, `SRC/src/arp.rs`, `bin/apk-ping.rs`, `icmp.rs`, `lib.rs`, `self_test.rs`, `sweep.rs`, `SRC/vectors/device_document.json`.

Not read: `README.md` and other `Documentation/` pages, lock files, pictures, `.gitignore`.

The runner line references under `DISCOVERY.Engine/SRC/RUNNER/` belong to another repository. Only those lines and their neighbours were checked, not that whole source.

*Part of APK.audio. MIT Licence.*
