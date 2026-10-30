# Smoke test — PLUGIN.PING

Is `PLUGIN.PING` deployed? Written by `.apk.scripts/smoke.py` from the module's own shape; what each check means is in that script's header.

← [Wiki home](../README.md)

**✅ PASS** — 2/2 checks, since 2026-10-30 12:51 EDT

| Check | Target | Result | Detail |
|---|---|---|---|
| pushed | [APK.plugin.discovery.PING](https://github.com/LikeDotAudio/APK.plugin.discovery.PING.git) | ✅ | HEAD is on origin |
| container | `Plugin-PING` | ✅ | running, healthy |

Re-run: `python3 .apk.scripts/smoke.py PODS/POD.THICK/PLUGINS/PLUGIN.PING`

<!-- smoke:sig 050c6faeb9fd since 2026-10-30 12:51 EDT -->
