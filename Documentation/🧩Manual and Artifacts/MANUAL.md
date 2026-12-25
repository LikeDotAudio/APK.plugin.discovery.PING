# PLUGIN.PING operator manual

← [Manual and Artifacts](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

This manual is in ASD-STE100 Simplified Technical English.

## Purpose

This plugin finds the hosts that are connected to the network segments of the node. It sends one ICMP echo and one ARP request to each address. It opens no port and asks no service for data.

## Before you start

- The broker must run on the node.
- The container must have the `NET_RAW` capability.
- Run one copy only on each network segment.

## Start the plugin

1. Open a terminal in the APK.audio monorepo.
2. Start the container:

```sh
COMPOSE_PROFILES=discovery docker compose -f 'PODS/POD.THICK/PLUGINS/PLUGIN.PING/Docker/docker-compose.yml' up -d
```

3. Subscribe to `APK.audio/System/Protocols/ping/Device/+`.
4. Wait 60 seconds for the first sweep.

## Screen description

The plugin has no screen of its own. The Discovery Engine shows each answering host on its Devices tab, with a `ping` service. The tunables are in `SRC/config.ini`.

![Keys of the shipped config.ini](../%F0%9F%93%B8Shots/config.png)

The picture shows the output of `grep` on the shipped `config.ini`.

## Operate

1. Read one JSON document for each host.
2. Read the `answered` field: `echo`, `arp` or `echo+arp`.
3. To change a tunable, copy `config.ini` and edit the copy.
4. Set `APK_PLUGIN_CONFIG` to the path of the copy.
5. Restart the container.

## Troubleshooting

| Problem | Cause | Action |
|---|---|---|
| `Agent/state` shows `unavailable` | The raw ICMP socket did not open | Add `cap_add: [NET_RAW]` and check the file capability in the image |
| A host shows `arp` only | The host drops ICMP | No action is necessary |
| A host has no `mac` | A router is between the node and the host | No action is possible |
| A host name is empty | The reverse DNS lookup has not finished | Wait one sweep |
| A live host disappears | It was silent for two sweeps | Check the host and its power saving mode |

## Limits

- The plugin sweeps a subnet wider than /22 as the /24 of the node only.
- The plugin sweeps at most 4096 addresses in one sweep.
- The plugin does not sweep container interfaces.
- The messages are not retained. A new subscriber waits for the next restate (30 seconds).

*Part of APK.audio. MIT Licence.*
