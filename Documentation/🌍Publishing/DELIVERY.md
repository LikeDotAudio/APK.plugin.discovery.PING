# PLUGIN.PING delivery

← [Publishing](INDEX.md) · [Repo README](../../README.md)

## Built

No Dockerfile here. `apk-ping` is compiled into the shared plugin image `apk-plugins:local` from the
`DISCOVERY.Engine/SRC` workspace, and that stage runs `setcap cap_net_raw+eip /usr/local/bin/apk-ping`:

```sh
docker build -f PODS/POD.THICK/DISCOVERY.Engine/Docker/Dockerfile --target plugins -t apk-plugins:local .
```

## Tested

By hand: `cd PODS/POD.THICK/DISCOVERY.Engine/SRC && cargo test -p apkaudio-ping` (20 tests, 2026-10-31, including
`nothing_this_agent_publishes_is_kept` and `the_device_document_meets_the_shared_vector`). CI:
`.github/workflows/ci.yml` runs the SDK's `plugin-ci.yml@sdk-v0.9` on push and PR.
The runner answers `outgoing/selftest_run` for module `ping`. Outside the image the binary has no
`cap_net_raw` and reports `unavailable`.

## Shipped

`Docker/docker-compose.yml` extends `plugin-host` (host networking, `cap_add: [NET_RAW]`) and is
`include:`d into compose project `apk-audio`; `Plugin-PING` starts on nodes whose roles include
`discovery`. DockTor's `PODS/POD.manager/MANAGER.Docktor/K8/up-stack.sh` rebuilds one stack.
Documents land on the broker; no live URL of its own.

## Not automated

* Plugin CI is red on GitHub until the repository secret `APK_DEPS_TOKEN` is set (the crate links the private LIB.MAC_LOOKUP (`maclookup-v0.3.0`); the 2026-10-31 run fails `cargo test` at `could not read Username`) — needs owner. A standalone build at `sdk-v0.9` / `maclookup-v0.3.0` is green locally (last bullet); in the monorepo the engine `[patch]` resolves both to the checkout.
* No registry: the image is built on each node.

## Delivered from the 2026-10-30 audit

PLUGIN.PING is one agent in the shared plugin image (`apk-plugins:local`, DISCOVERY.Engine workspace member) and runs as `Plugin-PING`.

- **`Device/{id}` contract test shared with DISCOVERY.Engine** — the document is built by one pure `device_document()` (`SRC/src/lib.rs`) and pinned by `SRC/vectors/device_document.json` (required/optional keys with JSON types, an example); test `the_device_document_meets_the_shared_vector`. The engine half (its `ping.rs` running the same vector through `members/PLUGIN.PING/vectors/`) is handed off to DISCOVERY.Engine. Verified: `cargo test -p apkaudio-ping` (20 pass).
- **MQTT client from the runner** — `run_ping_agent` takes `apk_plugin_runner::session::Session::new("ping", "sweep")…spawn_drained()` (unique client id per node and process, creds, paced backoff); the local `say`, `state_of`, `restate_state` are gone for `unkept::{say, restate, publications_of}`; `nothing_this_agent_publishes_is_kept` now asserts no `.publish(` in the crate at all. Verified by the same test run.
- **`parse_mac`/`format_mac` deleted** — `arp.rs` reads sysfs and ARP replies through `apkaudio_maclookup::Mac` (`parse_any`, `from_slice`, `to_string`), same upper-case form on the bus; test `macs_parse_and_print_through_the_shared_mac`.
- **CI pinned** — `.github/workflows/ci.yml` used `plugin-ci.yml@sdk-v0.5` (since re-pinned to `sdk-v0.7`); the MAC_LOOKUP tag pin, open then, is done (`maclookup-v0.2.0`, below).
- **`Device/{ip}` is a location view** — already keyed by the device id since RP-12 (`device_topic`, MAC wherever ARP gave one; `ip` is a field); now stated on `device_document()` and in PRINCIPLES, and the document carries `schema_version` (2; v2 made `status` the contract word `online`, was `reachable` — CC-02).
- **Compose volumes** — the copied `apk-audio-logs`/`mac-lookup-cache` block is replaced by `include:` of `../../../DISCOVERY.Engine/Docker/plugin-volumes.yml`; `docker compose config` is byte-identical before and after.
- **Compose `extends:` of plugin-base.yml** — Kept by design: the house plugin pattern (one base service for image, caps, broker env and healthcheck), recorded in PRINCIPLES.
- **Duplicated ARP parser in DATA.PI** — not this repo; handoff filed to DATA.PI to read PING's bus documents (or share the parse) instead of re-parsing `/proc/net/arp` in Python.
- **CC-02 state word** — the `Device/{id}` document said `status: "reachable"`, a word outside the contract state token; it now says `online` (`SRC/src/lib.rs` `device_document`, `SRC/vectors/device_document.json`, `schema_version` 2). DISCOVERY.Engine `ping.rs` and WEB.OsApi read no `status` from it. Verified: `python3 .apk.scripts/check_state_words.py` no longer names PLUGIN.PING; `cargo test -p apkaudio-ping` 20 pass (the vector test pins `online`).
- **LIB.MAC_LOOKUP pinned by tag** — `apkaudio-maclookup` moved from `rev = "7ba39dd…"` to `tag = "maclookup-v0.2.0"` (published 2026-10-31), so a standalone build gets the shared multi-writer cache and the typed `Mac`; the workspace keeps resolving it through the engine `[patch]`. Verified: workspace `cargo test -p` and a standalone clean copy (no local `[patch]`, tags fetched from GitHub) both pass.
- **SDK pins at `sdk-v0.7`** — runner, contracts and `plugin-ci.yml` (the peer session's re-pin, carried in this commit). Verified 2026-10-31: `git archive HEAD` alone, `cargo test --all-targets` against GitHub — 20 pass; plugin-ci's compose step reproduced (`plugin-base.yml` + `plugin-volumes.yml` from `sdk-v0.7`, `docker compose config -q`) passes. On GitHub the CI is red on GitHub until the repository secret `APK_DEPS_TOKEN` is set (the crate links the private LIB.MAC_LOOKUP (`maclookup-v0.2.0`); the 2026-10-31 run fails `cargo test` at `could not read Username`) — needs owner.
- **SDK `sdk-v0.9`** (PLAN-3432.01) — `SRC/Cargo.toml` takes the SDK at `tag = "sdk-v0.9"`; `.github/workflows/ci.yml` calls `plugin-ci.yml@sdk-v0.9`; LIB.MAC_LOOKUP at `maclookup-v0.3.0` (each released on `sdk-v0.9`). Verified 2026-10-31: the tree alone (`git archive`, no `.cargo` patch) against GitHub, `cargo test --workspace --locked` in `SRC` — 20 pass; one `apkaudio-contracts` in the lock.

## Delivered 2026-11-11 – 2026-11-12

From this repository's own commits (the commit message is the record):

- pin sdk-v2.4 and the providers re-released on it (ROAD-3731: contracts 2.4.0 published) (`6417c49`)
- ROAD-3731: error/warn prints go through apk_plugin_runner::elog! (4 lines) so they reach System/Log/<token>/<level> (`f0fde1d`)

## Releases
- **Released `2.0.0`, tag `v2.0.0`** (2026-11-01, ROAD-3452, the owner's V2) — on `sdk-v2.0` (contracts 2.0.0); every manifest says 2.0.0; GitHub release `v2.0.0`.
