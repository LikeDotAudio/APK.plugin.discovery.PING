# The character of PLUGIN.PING

← [Philosophy](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

## What it cares about

It cares about the quiet box: the GPIB gateway, the switch or the laptop that announces nothing. It also cares about being a polite guest on the network.

## Its voice

The crate header says what the agent does in one line: "“hello, are you there?” to every address on the bench" (`SRC/src/lib.rs:3`). The echo packet itself carries the text `APK.audio hello?`, "purely courtesy: anyone capturing the bench sees who is asking and why" (`SRC/src/icmp.rs:22`).

The log is short and uses signs: "answered", "silent for 2 sweeps — dropped" (`SRC/src/lib.rs:483`).

## Odd choices, and the scars behind them

- **An empty address is asked once.** On the bench 234 of 252 addresses are empty, so three rounds for all of them tripled the packets and taught nothing (`SRC/src/lib.rs:82`).
- **ARP beside ICMP.** A device on Wi-Fi power save answers about one echo in three (`SRC/src/arp.rs:6`).
- **The reply must come from the address that was asked.** An answer from a router for a host behind it is not that host (`SRC/src/lib.rs:357`).
- **A new MAC is a new box.** The same address with a different MAC starts a new `online_since` (`SRC/src/lib.rs:404`).
- **Raw socket, not the friendly one.** This bench ships `ping_group_range` = `1 0`, so no group may use the unprivileged ICMP socket (`SRC/src/icmp.rs:9`).

*Part of APK.audio. MIT Licence.*
