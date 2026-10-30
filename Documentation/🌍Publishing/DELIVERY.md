# PLUGIN.PING delivery

← [Publishing](INDEX.md) · [Repo README](../../README.md)

## Built

No Dockerfile here. `apk-ping` is compiled into the shared plugin image `apk-plugins:local` from the
`DISCOVERY.Engine/SRC` workspace, and that stage runs `setcap cap_net_raw+eip /usr/local/bin/apk-ping`:

```sh
docker build -f PODS/POD.THICK/DISCOVERY.Engine/Docker/Dockerfile --target plugins -t apk-plugins:local .
```

## Tested

By hand: `cargo test -p apkaudio-ping` (17 tests, including `nothing_this_agent_publishes_is_kept`).
The runner answers `outgoing/selftest_run` for module `ping`. Outside the image the binary has no
`cap_net_raw` and reports `unavailable`.

## Shipped

`Docker/docker-compose.yml` extends `plugin-host` (host networking, `cap_add: [NET_RAW]`) and is
`include:`d into compose project `apk-audio`; `Plugin-PING` starts on nodes whose roles include
`discovery`. DockTor's `PODS/POD.manager/MANAGER.Docktor/K8/up-stack.sh` rebuilds one stack.
Documents land on the broker; no live URL of its own.

## Not automated

* No CI builds or tests it.
* No registry: the image is built on each node.
