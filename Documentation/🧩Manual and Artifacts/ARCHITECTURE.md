# PLUGIN.PING architecture

Crate `apkaudio-ping` (`SRC/`, a member of the `DISCOVERY.Engine/SRC` workspace): an ICMP echo + ARP
sweep of every address the host can reach on its own segments, run as container `Plugin-PING`.

← [Manual and Artifacts](INDEX.md) · [Repo README](../../README.md)

## Use

```sh
cd PODS/POD.THICK/DISCOVERY.Engine/SRC && cargo test -p apkaudio-ping        # 17 tests
COMPOSE_PROFILES=discovery docker compose -f PODS/POD.THICK/PLUGINS/PLUGIN.PING/Docker/docker-compose.yml up -d
mosquitto_sub -t 'APK.audio/System/Protocols/ping/#' -v
```

## Files (`SRC/src/`)

| File | Role |
|---|---|
| `bin/apk-ping.rs` | `apk_plugin_runner::main!(token = "ping", run = [run_ping_agent])` |
| `lib.rs` | `run_ping_agent`, `ask` (rounds), `listen`, `settle` (drops), `device_document` (the pure `Device/{id}` builder), reverse-DNS `Resolver`; the client is the runner's `Session`, publishes go through `unkept` |
| `icmp.rs` | raw ICMP socket, echo build, checksum, reply parse |
| `arp.rs` | AF_PACKET ARP who-has and reply parse (MACs through LIB.MAC_LOOKUP's `Mac`) |
| `sweep.rs` | `/proc/net/arp` read, interface list, `plan` (targets), `is_plumbing` |
| `self_test.rs` | module `ping` self test |

## Flow

1. Open the raw ICMP socket; on failure restate `Agent/state = unavailable` forever. Open the ARP
   socket; without it, echo only.
2. Every 60 s (`sweep_interval_s`; all sweep tunables are `[ping]` keys in `config.ini`, read by `Settings`): `plan` the targets — every address of each non-plumbing subnet
   (wider than /22 narrowed to the host's /24) plus every complete ARP neighbour, capped at 4096.
3. `ask`: up to three rounds, 10 ms apart per send, 2 s listen per round; rounds 2–3 only ask hosts
   alive last sweep and still silent.
4. Re-read the ARP table for MACs; `settle` builds one document per answering host
   with `device_document` (`schema_version, ip, mac, vendor, hostname, interface, subnet, rtt_ms,
   answered, status, last_online, online_since, presence_topic` — the shape in
   `SRC/vectors/device_document.json`), `say`s the changed ones to
   `APK.audio/System/Protocols/ping/Device/{id}` (`device_topic`: the sighting's device id, built by
   `topics::protocols`), reports presence (keyed on MAC) with the row linked
   (`presence::seen(&sighting, Some(&topic))`), and drops a host after two silent sweeps (`gone` +
   `unlink`). The loop ticks the runner once per pass and `ask` once per round.
5. Every 30 s every held document and the agent state are said again.

## Readers

`DISCOVERY.Engine/SRC/ENGINE/src/ping.rs` (a `ping` service per device row; ARP candidates for
`scanner/arp.rs`) and WEB.OsApi's `bus_readings.py`.
