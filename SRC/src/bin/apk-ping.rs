// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apk-ping` — the ICMP echo sweep as its own container. Host networking, and
//! one of the binaries in the plugin image carrying NET_RAW (see Dockerfile).

apk_plugin_runner::main!(token = "ping", lib = apkaudio_ping, run = [run_ping_agent]);
