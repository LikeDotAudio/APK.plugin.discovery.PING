# Development ideas in PLUGIN.PING

← [Notes and Ideas](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

These are directions that the code and its history show. This page holds no to-do list. Roadmap items live only in the monorepo `roadmap.htm`.

## One asker for liveness

The Discovery Engine takes its ARP candidates from this tree, so the engine no longer sends ARP itself. WEB.OsApi reads the same rows and no longer pings. One place asks the network, and others read.

## Echo and ARP as two witnesses

The `answered` field keeps which witness replied. A reader can tell a box that drops ICMP from a box that is gone.

## Errors to the bus log

ROAD-3731 sends error and warning lines through `elog!`, so they also reach `System/Log/<token>/<level>`.

*Part of APK.audio. MIT Licence.*
