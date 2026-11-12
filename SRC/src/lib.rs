// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apkaudio-ping` — "hello, are you there?" to every address on the bench.
//!
//! Every other discovery agent hears only what ANNOUNCES itself: mDNS names,
//! PTP clocks, SAP sessions, Dante, AVDECC. A box that says nothing — a GPIB
//! gateway, a switch, a laptop, an instrument between announcements — was
//! invisible until something happened to talk to it. This agent asks.
//!
//! # What it does, and all it does
//!
//! Once a sweep ([`Settings::sweep_interval`]), one ICMP echo to each address on the
//! subnets this host sits on and to every neighbour already in the ARP table
//! ([`sweep`]), paced at [`Settings::send_gap`]. What answers is connected. For each
//! host that answers, and only for those, it looks the host up further —
//! still without asking the host anything: the MAC from the ARP table (the
//! echo itself put it there), the manufacturer behind that MAC, and the name
//! reverse DNS holds for the address.
//!
//! No port is opened, no service is queried. `*IDN?` is not sent — the VISA
//! hunter does that — and 5025 is never touched for liveness.
//!
//! # Topics
//!
//! ```text
//! APK.audio/System/Protocols/ping/Device/{id}   ← one JSON document per host
//! ```
//!
//! `{id}` is the host's device id ([`Sighting::device_id`], sanitised to one
//! topic level) — the MAC wherever the ARP table has one, the address only for
//! a host behind a router — so the bus row and the presence document name the
//! same box (RP-12). The address is in the document's `ip` field.
//!
//! NOT KEPT: QoS 0, retain clear, said when it changes and restated every
//! [`Settings::restate`]. `rtt_ms` moves on every sweep, so it is carried but does not
//! count as a change. A host that misses [`Settings::misses_to_gone`] sweeps in a row is
//! dropped: it stops being said, and its presence goes inactive.
//!
//! Presence is `Discovery/ping/{id}`, keyed on the MAC wherever the ARP table
//! gave one — the address is where a host is, not who it is, and DHCP moves it.

pub mod arp;
pub mod icmp;
pub mod sweep;

use apkaudio_contracts::agent_state::AgentReport;
use apkaudio_contracts::device_publish::Sighting;
use apkaudio_contracts::device_record::DeviceRecordStatus;
use apkaudio_contracts::presence;
use apkaudio_contracts::topics::{self, sanitize_segment};
use apk_plugin_runner::session::Session;
use apk_plugin_runner::unkept::{publications_of, restate, say};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// This crate's `config.ini`, compiled in. `APK_PLUGIN_CONFIG` overrides it
/// with a file, exactly as the runner does for the published config.
pub const CONFIG_INI: &str = include_str!("../config.ini");

/// The sweep's tunables — every one a key under `[ping]` in `config.ini`, read
/// here and nowhere else. The compiled-in file declares all of them (a test
/// holds that), so it is also the default: an override file that leaves a key
/// out or writes it wrong gets the compiled-in value for that key, said once.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// `sweep_interval_s` — time between sweeps. Two missed sweeps must stay
    /// inside the bench's five-minute trust window.
    pub sweep_interval: Duration,
    /// `send_gap_ms` — pause between echoes, so a /24 never looks like a flood.
    pub send_gap: Duration,
    /// `reply_window_ms` — how long to keep listening after the last echo of a round.
    pub reply_window: Duration,
    /// `rounds` — rounds per sweep. The first asks everything; each later one
    /// asks again only a host that was ALIVE LAST SWEEP and has not answered
    /// yet. A device on Wi-Fi power save answers about one echo in three, and
    /// one echo a sweep lost that coin toss most minutes — that is the case the
    /// retries are for.
    ///
    /// AN ADDRESS NOBODY HAS EVER ANSWERED FROM GETS ONE ECHO AND ONE ARP A
    /// SWEEP, not one per round. On this bench 234 of 252 addresses are empty,
    /// so retrying them tripled the packets, the syscalls and the listening,
    /// every minute, to learn nothing (PLAN-3319.01). A new box is still found
    /// on its first sweep by the ARP who-has, which nothing on the segment can
    /// ignore and stay reachable.
    pub rounds: usize,
    /// `restate_s` — how often every live host's document is said again.
    pub restate: Duration,
    /// `misses_to_gone` — consecutive silent sweeps before a host is dropped.
    pub misses_to_gone: u32,
    /// `max_targets` — hard ceiling on addresses per sweep, whatever the
    /// interfaces say. `rounds × max_targets` must fit the 16-bit echo sequence.
    pub max_targets: usize,
    /// `widest_prefix` — widest subnet swept whole; anything wider is narrowed
    /// to the host's own /24.
    pub widest_prefix: u32,
}

impl Settings {
    /// `[ping]` out of `text`, every key required: the names of the keys
    /// missing or unreadable, otherwise.
    pub fn from_ini(text: &str) -> Result<Self, String> {
        let config = apk_plugin_runner::ini_to_json(text);
        let section = config
            .as_object()
            .and_then(|s| s.iter().find(|(name, _)| name.eq_ignore_ascii_case(self_test::MODULE)))
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        let mut bad = Vec::new();
        let mut num = |k: &str, min: f64, max: f64| -> f64 {
            match section.get(k).and_then(|v| v.as_str()).and_then(|v| v.trim().parse::<f64>().ok()) {
                Some(n) if n.is_finite() && n >= min && n <= max => n,
                _ => {
                    bad.push(format!("{k} (a number {min}..={max})"));
                    min
                }
            }
        };
        let settings = Settings {
            sweep_interval: Duration::from_secs_f64(num("sweep_interval_s", 1.0, 3600.0)),
            send_gap: Duration::from_secs_f64(num("send_gap_ms", 0.0, 1000.0) / 1000.0),
            reply_window: Duration::from_secs_f64(num("reply_window_ms", 0.0, 60_000.0) / 1000.0),
            rounds: num("rounds", 1.0, 16.0) as usize,
            restate: Duration::from_secs_f64(num("restate_s", 1.0, 3600.0)),
            misses_to_gone: num("misses_to_gone", 1.0, 100.0) as u32,
            max_targets: num("max_targets", 1.0, 65_536.0) as usize,
            widest_prefix: num("widest_prefix", 8.0, 30.0) as u32,
        };
        if bad.is_empty() && settings.rounds * settings.max_targets > 65_536 {
            bad.push("rounds × max_targets (at most 65536, the echo sequence space)".into());
        }
        if bad.is_empty() {
            Ok(settings)
        } else {
            Err(format!("[{}] {}", self_test::MODULE, bad.join(", ")))
        }
    }

    /// The file `APK_PLUGIN_CONFIG` names, else the compiled-in config. An
    /// override that does not read is said and the compiled-in one used.
    pub fn load() -> Self {
        let compiled = || Self::from_ini(CONFIG_INI).expect("compiled-in config.ini declares every [ping] tunable");
        match std::env::var("APK_PLUGIN_CONFIG").ok().map(|p| (std::fs::read_to_string(&p), p)) {
            Some((Ok(text), path)) => Self::from_ini(&text).unwrap_or_else(|why| {
                apk_plugin_runner::elog!(warn, "⚠️  [PING] {path}: {why} — using the compiled-in sweep settings");
                compiled()
            }),
            _ => compiled(),
        }
    }
}

/// What one address said this sweep.
#[derive(Debug, Default, Clone)]
struct Heard {
    /// Echo round trip, when an echo came back.
    rtt_ms: Option<f64>,
    /// The MAC an ARP reply came from, when one did.
    arp_mac: Option<String>,
}

impl Heard {
    fn answered(&self) -> &'static str {
        match (self.rtt_ms.is_some(), self.arp_mac.is_some()) {
            (true, true) => "echo+arp",
            (true, false) => "echo",
            _ => "arp",
        }
    }
}

/// One host that has answered.
struct Host {
    interface: String,
    subnet: String,
    mac: Option<String>,
    online_since: u64,
    rtt_ms: Option<f64>,
    misses: u32,
    /// The presence id it was reported under, so it can be said gone.
    device_id: String,
    /// Its bus row, `Device/{device_id}`, so the runner's leaves can be unlinked.
    topic: String,
    document: String,
    /// The document without `rtt_ms` and `answered` — what decides whether
    /// there is news. Both move sweep to sweep on a flaky link.
    stable: String,
}

/// One host's bus row, keyed by its device id — the contract's identity, never
/// the bare address (RP-12) — and built by the contract (RP-07).
fn device_topic(sighting: &Sighting) -> Result<String, topics::TopicError> {
    topics::protocols("ping", &["Device", &sanitize_segment(&sighting.device_id())])
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Blocking agent loop — run on a dedicated thread.
pub fn run_ping_agent(mqtt_host: &str, mqtt_port: u16) {
    let settings = Settings::load();
    // The runner's one session constructor: credentials, keep-alive, a client
    // id unique per node and process, and the paced broker backoff.
    let mqtt_client = Session::new("ping", "sweep").to(mqtt_host, mqtt_port).capacity(64).spawn_drained();

    let socket = match icmp::IcmpSocket::open() {
        Ok(s) => s,
        Err(e) => {
            let why = format!("cannot open an ICMP socket ({e}) — needs CAP_NET_RAW");
            apk_plugin_runner::elog!(error, "🛑 [PING] {why}");
            // No socket, no sweep: a fault this agent cannot serve past. It
            // stays up saying so (never returns), and the loopback says `failed`.
            apk_plugin_runner::loopback::fatal(why.clone());
            let state = publications_of("PING", AgentReport::unavailable("ping", &why));
            // Unkept, so the reason is restated for as long as it holds.
            loop {
                restate(&mqtt_client, &state);
                std::thread::sleep(settings.restate);
            }
        }
    };

    // ARP is the second hello; without it the sweep still runs on echo alone.
    let arp_socket = match arp::ArpSocket::open() {
        Ok(s) => Some(s),
        Err(e) => {
            apk_plugin_runner::elog!(warn, "⚠️  [PING] no ARP socket ({e}) — echo only");
            None
        }
    };
    let state = publications_of("PING", AgentReport::listening("ping", "ICMP echo + ARP sweep"));
    let vendors = apkaudio_maclookup::MacVendors::start();
    let names = Resolver::start();
    let id = (std::process::id() & 0xFFFF) as u16;
    let mut hosts: HashMap<Ipv4Addr, Host> = HashMap::new();
    let mut last_sweep: Option<Instant> = None;
    let mut last_restate = Instant::now();

    loop {
        // RP-09: one tick per pass arms the runner's stall watchdog for this
        // agent; `ask` ticks once per round as well, because a full sweep of
        // max_targets can outlast the stall window on its own.
        apk_plugin_runner::tick();
        if last_sweep.is_none_or(|t| t.elapsed() >= settings.sweep_interval) {
            last_sweep = Some(Instant::now());
            let arp = sweep::read_arp();
            let interfaces = sweep::interfaces();
            let mut targets = sweep::plan(&interfaces, &arp, settings.widest_prefix);
            targets.truncate(settings.max_targets);
            let links: HashMap<String, arp::Link> = interfaces
                .iter()
                .filter(|(name, ip, _)| !sweep::is_plumbing(name) && !ip.is_loopback())
                .filter_map(|(name, ip, _)| arp::Link::of(name, *ip).map(|l| (name.clone(), l)))
                .collect();
            let known: std::collections::HashSet<Ipv4Addr> = hosts.keys().copied().collect();
            let replies = ask(&settings, &socket, arp_socket.as_ref(), &links, id, &targets, &known);
            println!("🏓 [PING] {} of {} address(es) answered", replies.len(), targets.len());
            // Read AFTER the echoes: answering filled the neighbour table.
            let macs = sweep::macs(&sweep::read_arp());
            settle(&mqtt_client, &mut hosts, &targets, &replies, &macs, &vendors, &names, settings.misses_to_gone);
            restate(&mqtt_client, &state);
        }
        if last_restate.elapsed() >= settings.restate {
            last_restate = Instant::now();
            for host in hosts.values() {
                say(&mqtt_client, host.topic.clone(), host.document.clone());
            }
            restate(&mqtt_client, &state);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Ask every target, in up to [`Settings::rounds`] rounds; returns who answered.
///
/// Each round sends one echo — and, for an address on a local subnet not yet
/// heard on ARP, one ARP who-has — to everything still silent, paced at
/// [`Settings::send_gap`], then listens for [`Settings::reply_window`].
fn ask(
    settings: &Settings,
    icmp: &icmp::IcmpSocket,
    arp: Option<&arp::ArpSocket>,
    links: &HashMap<String, arp::Link>,
    id: u16,
    targets: &[sweep::Target],
    known: &std::collections::HashSet<Ipv4Addr>,
) -> HashMap<Ipv4Addr, Heard> {
    let mut sent: HashMap<u16, (Ipv4Addr, Instant)> = HashMap::new();
    let mut heard: HashMap<Ipv4Addr, Heard> = HashMap::new();
    let asked: std::collections::HashSet<Ipv4Addr> = targets.iter().map(|t| t.ip).collect();

    for round in 0..settings.rounds {
        apk_plugin_runner::tick();
        let pending = pending_for_round(targets, &heard, known, round);
        if pending.is_empty() {
            break;
        }
        for (i, target) in pending.iter().enumerate() {
            // Unique per round, so a late reply to round 1 is not credited to
            // whatever round 2 sent under the same number.
            let seq = (round * settings.max_targets + i) as u16;
            if icmp.send_echo(target.ip, id, seq).is_ok() {
                sent.insert(seq, (target.ip, Instant::now()));
            }
            let wants_arp = heard.get(&target.ip).is_none_or(|h| h.arp_mac.is_none());
            if let (Some(arp), Some(link), true) = (arp, links.get(&target.interface), wants_arp) {
                let _ = arp.ask(link, target.ip);
            }
            listen(icmp, arp, id, settings.send_gap, &sent, &asked, &mut heard);
        }
        listen(icmp, arp, id, settings.reply_window, &sent, &asked, &mut heard);
    }
    heard
}

/// Who round `round` asks: everything not yet echo-answered on the first,
/// and after that only what is ALSO in `known` (alive last sweep). See [`Settings::rounds`].
fn pending_for_round<'t>(
    targets: &'t [sweep::Target],
    heard: &HashMap<Ipv4Addr, Heard>,
    known: &std::collections::HashSet<Ipv4Addr>,
    round: usize,
) -> Vec<&'t sweep::Target> {
    targets
        .iter()
        .filter(|t| heard.get(&t.ip).is_none_or(|h| h.rtt_ms.is_none()))
        .filter(|t| round == 0 || known.contains(&t.ip))
        .collect()
}

/// Take every echo reply and ARP reply that arrives within `window`.
fn listen(
    icmp: &icmp::IcmpSocket,
    arp: Option<&arp::ArpSocket>,
    id: u16,
    window: Duration,
    sent: &HashMap<u16, (Ipv4Addr, Instant)>,
    asked: &std::collections::HashSet<Ipv4Addr>,
    heard: &mut HashMap<Ipv4Addr, Heard>,
) {
    let start = Instant::now();
    loop {
        let left = window.saturating_sub(start.elapsed());
        let mut fds = vec![libc::pollfd { fd: icmp.fd(), events: libc::POLLIN, revents: 0 }];
        if let Some(a) = arp {
            fds.push(libc::pollfd { fd: a.fd, events: libc::POLLIN, revents: 0 });
        }
        // SAFETY: fds is a live array of pollfd for its length.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, left.as_millis() as i32) };
        if ready > 0 {
            while let Ok(Some((from, seq))) = icmp.recv_reply(id, Duration::ZERO) {
                // The reply must come from the address asked: a router's
                // answer for a host behind it is not that host.
                if let Some((ip, at)) = sent.get(&seq).filter(|(ip, _)| *ip == from) {
                    // TRAFFIC, counted for the loopback telemetry (ROAD-3478):
                    // an echo reply from the address that was asked.
                    apk_plugin_runner::loopback::packet_received();
                    let h = heard.entry(*ip).or_default();
                    h.rtt_ms.get_or_insert(at.elapsed().as_secs_f64() * 1000.0);
                }
            }
            if let Some(a) = arp {
                while let Some((ip, mac)) = a.take() {
                    // Only answers to OUR question: the wire is full of other
                    // hosts' ARP traffic.
                    if asked.contains(&ip) {
                        // TRAFFIC (ROAD-3478): an ARP reply to OUR question.
                        apk_plugin_runner::loopback::packet_received();
                        heard.entry(ip).or_default().arp_mac.get_or_insert(mac);
                    }
                }
            }
        }
        if ready < 0 || start.elapsed() >= window {
            return;
        }
    }
}

/// Fold one sweep's answers into `hosts`, saying what changed.
fn settle(
    mqtt_client: &rumqttc::Client,
    hosts: &mut HashMap<Ipv4Addr, Host>,
    targets: &[sweep::Target],
    replies: &HashMap<Ipv4Addr, Heard>,
    macs: &HashMap<Ipv4Addr, String>,
    vendors: &apkaudio_maclookup::MacVendors,
    names: &Resolver,
    misses_to_gone: u32,
) {
    let now = unix_now();
    for target in targets {
        let Some(heard) = replies.get(&target.ip) else { continue };
        // An ARP reply is the MAC answering now; the table is the fallback.
        let mac = heard.arp_mac.clone().or_else(|| macs.get(&target.ip).cloned());
        let vendor = mac.as_deref().and_then(|m| vendors.vendor(m));
        let hostname = names.name_of(target.ip);
        let previous = hosts.get(&target.ip);
        // A different MAC at the same address is a different box: DHCP gave
        // the lease away. Its spell starts now.
        let same_box = previous.is_some_and(|h| h.mac == mac || h.mac.is_none());
        let online_since = if same_box { previous.map(|h| h.online_since).unwrap_or(now) } else { now };
        if previous.is_none() {
            println!("   👋 [PING] {} answered ({})", target.ip, mac.as_deref().unwrap_or("no MAC"));
        }

        let sighting = sighting_for(target.ip, mac.as_deref(), vendor.as_deref(), hostname.as_deref());
        let topic = match device_topic(&sighting) {
            Ok(topic) => topic,
            Err(e) => {
                apk_plugin_runner::elog!(warn, "   ⚠️  [PING] {} has no bus row: {e}", target.ip);
                continue;
            }
        };
        if let Some(old) = previous.filter(|h| h.device_id != sighting.device_id()) {
            if old.mac.is_none() {
                // The same box, now known by its MAC: its presence moves.
                apk_plugin_runner::presence::retire(&old.device_id, &sighting);
            } else {
                // A different MAC at this address is a different box.
                apk_plugin_runner::presence::gone(&old.device_id);
            }
            apk_plugin_runner::presence::unlink(&old.topic);
        }
        // The row is linked: the runner keeps `{topic}/presence_topic` and the
        // identity beside it, so the row and `Discovery/ping/{id}` join.
        apk_plugin_runner::presence::seen(&sighting, Some(&topic));

        let mut body = device_document(
            target,
            mac.as_deref(),
            vendor.as_deref(),
            hostname.as_deref(),
            heard,
            online_since,
            sighting.topic().ok(),
        );
        let document = body.to_string();
        if let Some(map) = body.as_object_mut() {
            map.remove("rtt_ms");
            map.remove("answered");
        }
        let stable = body.to_string();
        if previous.map(|h| (&h.stable, &h.topic)) != Some((&stable, &topic)) {
            say(mqtt_client, topic.clone(), document.clone());
        }
        hosts.insert(
            target.ip,
            Host {
                interface: target.interface.clone(),
                subnet: target.subnet.clone(),
                mac,
                online_since,
                rtt_ms: heard.rtt_ms,
                misses: 0,
                device_id: sighting.device_id(),
                topic,
                document,
                stable,
            },
        );
    }

    // Silence. A host is dropped only after `misses_to_gone` sweeps in a row: one
    // lost echo on a busy switch is not a departure.
    let mut gone = Vec::new();
    for (ip, host) in hosts.iter_mut() {
        if !replies.contains_key(ip) {
            host.misses += 1;
            if host.misses >= misses_to_gone {
                gone.push(*ip);
            }
        }
    }
    for ip in gone {
        if let Some(host) = hosts.remove(&ip) {
            println!(
                "   ⌛ [PING] {ip} silent for {misses_to_gone} sweeps — dropped (was on {} {}, {:?} ms)",
                host.interface, host.subnet, host.rtt_ms
            );
            apk_plugin_runner::presence::gone(&host.device_id);
            apk_plugin_runner::presence::unlink(&host.topic);
            names.forget(ip);
        }
    }
}

/// The `Device/{id}` document's shape version. Bumped when a key is renamed,
/// removed or changes meaning; adding a key does not bump it. The shape itself
/// is pinned by `vectors/device_document.json`, which DISCOVERY.Engine's
/// `ping.rs` (the one consumer, reading sweep candidates) runs as well.
pub const DEVICE_DOCUMENT_SCHEMA: u32 = 2;

/// One answering host's bus document — pure, so the contract test builds the
/// exact thing the agent says.
///
/// A LOCATION VIEW, NOT AN IDENTITY: the row is keyed by the device id (the
/// MAC wherever ARP gave one), and `ip` is only where the box answered this
/// sweep. Identity lives in the linked presence document (`presence_topic`).
fn device_document(
    target: &sweep::Target,
    mac: Option<&str>,
    vendor: Option<&str>,
    hostname: Option<&str>,
    heard: &Heard,
    online_since: u64,
    presence_topic: Option<String>,
) -> serde_json::Value {
    serde_json::json!({
        "schema_version": DEVICE_DOCUMENT_SCHEMA,
        "ip": target.ip.to_string(),
        "mac": mac,
        "vendor": vendor,
        "hostname": hostname,
        "interface": target.interface,
        "subnet": target.subnet,
        "rtt_ms": heard.rtt_ms.map(|ms| (ms * 100.0).round() / 100.0),
        // `echo`, `arp` or both — `arp` alone is a box on the wire that
        // drops or ignores ping.
        "answered": heard.answered(),
        "status": "online",
        "last_online": presence::ONLINE_NOW,
        "online_since": online_since,
        "presence_topic": presence_topic,
    })
}

/// One answering host, as a presence sighting. Identity is the MAC when the
/// ARP table has one; a host reached through a router has none, and only
/// then does the address stand in.
fn sighting_for(ip: Ipv4Addr, mac: Option<&str>, vendor: Option<&str>, hostname: Option<&str>) -> Sighting {
    Sighting::new("ping", mac.unwrap_or(&ip.to_string()))
        .class("Network Host")
        .made_by(vendor.unwrap_or("-"), hostname.unwrap_or("-"))
        .notes(&format!("answers ICMP echo at {ip}"))
        .status(DeviceRecordStatus::Discovered)
}

/// Reverse DNS off the sweep's thread. A lookup with no PTR record can take
/// the resolver's full timeout, and a sweep must not wait on a hundred of
/// them — so names arrive on the NEXT sweep after a host first answers.
struct Resolver {
    names: Arc<Mutex<HashMap<Ipv4Addr, Option<String>>>>,
    ask: std::sync::mpsc::Sender<Ipv4Addr>,
}

impl Resolver {
    fn start() -> Self {
        let names: Arc<Mutex<HashMap<Ipv4Addr, Option<String>>>> = Arc::default();
        let (ask, rx) = std::sync::mpsc::channel::<Ipv4Addr>();
        let out = Arc::clone(&names);
        std::thread::spawn(move || {
            while let Ok(ip) = rx.recv() {
                let name = reverse_lookup(ip);
                if let Ok(mut m) = out.lock() {
                    m.insert(ip, name);
                }
            }
        });
        Resolver { names, ask }
    }

    /// The name if it is known; otherwise queue the lookup and say nothing yet.
    fn name_of(&self, ip: Ipv4Addr) -> Option<String> {
        let mut m = self.names.lock().ok()?;
        match m.get(&ip) {
            Some(name) => name.clone(),
            None => {
                m.insert(ip, None);
                let _ = self.ask.send(ip);
                None
            }
        }
    }

    fn forget(&self, ip: Ipv4Addr) {
        if let Ok(mut m) = self.names.lock() {
            m.remove(&ip);
        }
    }
}

fn reverse_lookup(ip: Ipv4Addr) -> Option<String> {
    let addr = libc::sockaddr_in {
        sin_family: libc::AF_INET as libc::sa_family_t,
        sin_port: 0,
        sin_addr: libc::in_addr { s_addr: u32::from_ne_bytes(ip.octets()) },
        sin_zero: [0; 8],
    };
    let mut host = [0 as libc::c_char; 256];
    // SAFETY: addr and host outlive the call; NI_NAMEREQD makes a missing PTR
    // an error rather than the address echoed back as a "name".
    let rc = unsafe {
        libc::getnameinfo(
            &addr as *const libc::sockaddr_in as *const libc::sockaddr,
            std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            host.as_mut_ptr(),
            host.len() as libc::socklen_t,
            std::ptr::null_mut(),
            0,
            libc::NI_NAMEREQD,
        )
    };
    if rc != 0 {
        return None;
    }
    // SAFETY: getnameinfo NUL-terminates on success.
    let name = unsafe { std::ffi::CStr::from_ptr(host.as_ptr()) }.to_string_lossy().trim_end_matches('.').to_string();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_compiled_in_config_declares_every_tunable_at_its_documented_value() {
        let s = Settings::from_ini(CONFIG_INI).expect("config.ini declares every [ping] tunable");
        assert_eq!(s.sweep_interval, Duration::from_secs(60));
        assert_eq!(s.send_gap, Duration::from_millis(10));
        assert_eq!(s.reply_window, Duration::from_secs(2));
        assert_eq!((s.rounds, s.misses_to_gone, s.max_targets, s.widest_prefix), (3, 2, 4096, 22));
        assert_eq!(s.restate, Duration::from_secs(30));
        // two silent sweeps stay inside the five-minute trust window
        assert!(s.sweep_interval * s.misses_to_gone < Duration::from_secs(300));
    }

    #[test]
    fn a_missing_or_wrong_tunable_is_named_not_guessed() {
        let why = Settings::from_ini("[ping]\nsweep_interval_s = soon\n").unwrap_err();
        assert!(why.contains("sweep_interval_s") && why.contains("rounds") && why.contains("widest_prefix"), "{why}");
        let wide = CONFIG_INI.replace("max_targets = 4096", "max_targets = 65536");
        assert!(Settings::from_ini(&wide).unwrap_err().contains("echo sequence"));
    }

    use super::*;

    /// The manifest the binary compiles in parses, declares the loopback port
    /// and lists the keys of config.ini's [ping] it reads (ROAD-3478).
    /// None is unread: `enabled` is read by apk-plugin-runner (module_enabled).
    #[test]
    fn the_compiled_in_manifest_parses_and_reads_every_config_key() {
        let manifest = apkaudio_contracts::embedded_manifest!().expect("agent.toml parses");
        assert_eq!(manifest.name, "ping");
        assert_eq!(manifest.telemetry_port, 8209);
        let config = apk_plugin_runner::ini_to_json(include_str!("../config.ini"));
        let keys: Vec<&str> = config["ping"].as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(manifest.unread_config_keys(keys), Some(0), "every [ping] key is read — `enabled` by the runner (module_enabled)");
    }

    /// Retries are for hosts that were alive last sweep; an address nobody ever
    /// answered from is asked once a sweep, and an echo already heard never again.
    #[test]
    fn later_rounds_retry_only_the_hosts_alive_last_sweep() {
        let t = |last: u8| sweep::Target {
            ip: Ipv4Addr::new(44, 44, 44, last),
            interface: "eth0".into(),
            subnet: "44.44.44.0/24".into(),
        };
        let targets = vec![t(1), t(2), t(3)];
        let known: std::collections::HashSet<Ipv4Addr> = [Ipv4Addr::new(44, 44, 44, 2), Ipv4Addr::new(44, 44, 44, 3)].into();
        let mut heard: HashMap<Ipv4Addr, Heard> = HashMap::new();
        let ips = |v: Vec<&sweep::Target>| v.iter().map(|t| t.ip.octets()[3]).collect::<Vec<_>>();
        assert_eq!(ips(pending_for_round(&targets, &heard, &known, 0)), vec![1, 2, 3], "round 0 asks everything");
        heard.insert(Ipv4Addr::new(44, 44, 44, 3), Heard { rtt_ms: Some(0.3), arp_mac: None });
        assert_eq!(ips(pending_for_round(&targets, &heard, &known, 1)), vec![2], "only known and still silent");
        // An ARP-only answer is not an echo: a known host is still retried for one.
        heard.insert(Ipv4Addr::new(44, 44, 44, 2), Heard { rtt_ms: None, arp_mac: Some("aa".into()) });
        assert_eq!(ips(pending_for_round(&targets, &heard, &known, 2)), vec![2]);
    }

    /// The unkept policy, enforced rather than documented: this crate never
    /// calls `publish` itself; every statement goes through the runner's
    /// `unkept::say` / `restate` (QoS 0, retain clear).
    #[test]
    fn nothing_this_agent_publishes_is_kept() {
        let call = format!(".{}(", "publish");
        for (name, source) in [("lib.rs", include_str!("lib.rs")), ("sweep.rs", include_str!("sweep.rs")), ("arp.rs", include_str!("arp.rs")), ("icmp.rs", include_str!("icmp.rs"))] {
            assert_eq!(source.matches(&call).count(), 0, "{name}: publish only through unkept::say");
        }
        assert!(include_str!("lib.rs").contains("unkept::{publications_of, restate, say}"));
    }

    /// THE `Device/{id}` CONTRACT, from the vector DISCOVERY.Engine reads too:
    /// every key the vector requires is present with the declared JSON type,
    /// nothing outside `required ∪ optional` is said, and the example the
    /// engine parses is one this builder could have produced.
    #[test]
    fn the_device_document_meets_the_shared_vector() {
        let vector: serde_json::Value = serde_json::from_str(include_str!("../vectors/device_document.json")).unwrap();
        assert_eq!(vector["schema_version"], DEVICE_DOCUMENT_SCHEMA, "bump the vector with the schema");
        let target = sweep::Target { ip: Ipv4Addr::new(44, 44, 44, 222), interface: "eth0".into(), subnet: "44.44.44.0/24".into() };
        let heard = Heard { rtt_ms: Some(0.414), arp_mac: Some("00:30:D3:0A:1B:2C".into()) };
        let sighting = sighting_for(target.ip, Some("00:30:D3:0A:1B:2C"), None, None);
        let doc = device_document(&target, Some("00:30:D3:0A:1B:2C"), Some("Agilent"), None, &heard, 1_761_000_000, sighting.topic().ok());
        let doc = doc.as_object().unwrap();
        let kind_of = |v: &serde_json::Value| match v {
            serde_json::Value::Null => "null",
            serde_json::Value::Bool(_) => "boolean",
            serde_json::Value::Number(_) => "number",
            serde_json::Value::String(_) => "string",
            _ => "other",
        };
        let required = vector["required"].as_object().unwrap();
        let optional = vector["optional"].as_object().unwrap();
        for (key, kinds) in required {
            let got = doc.get(key).unwrap_or_else(|| panic!("required key `{key}` missing"));
            assert!(kinds.as_array().unwrap().iter().any(|k| k == kind_of(got)), "`{key}` is {}", kind_of(got));
        }
        for (key, value) in doc {
            let kinds = required.get(key).or_else(|| optional.get(key)).unwrap_or_else(|| panic!("`{key}` is not in the vector"));
            assert!(kinds.as_array().unwrap().iter().any(|k| k == kind_of(value)), "`{key}` is {}", kind_of(value));
        }
        assert_eq!(doc["ip"], "44.44.44.222");
        // CC-02: the state word is the contract's token word, never a local one.
        assert_eq!(doc["status"], "online");
        assert_eq!(vector["example"]["status"], "online");
        assert_eq!(vector["example"]["ip"], "44.44.44.222");
        for key in vector["example"].as_object().unwrap().keys() {
            assert!(required.contains_key(key) || optional.contains_key(key), "example key `{key}` undeclared");
        }
    }

    /// RP-12 / RP-07: the row is keyed by the device id, built by the contract,
    /// so a box DHCP moves keeps its row and a host behind a router (no MAC)
    /// falls back to its address the contract's way.
    #[test]
    fn a_host_is_one_topic_keyed_by_its_identity() {
        let a = sighting_for(Ipv4Addr::new(44, 44, 44, 152), Some("00:0A:92:01:56:A3"), None, None);
        let b = sighting_for(Ipv4Addr::new(44, 44, 44, 155), Some("00:0A:92:01:56:A3"), None, None);
        let topic = device_topic(&a).unwrap();
        assert_eq!(topic, device_topic(&b).unwrap(), "same MAC, same row");
        assert_eq!(
            topic,
            topics::protocols("ping", &["Device", &sanitize_segment(&a.device_id())]).unwrap()
        );
        assert!(!topic.contains("44_44_44_152"), "the row is not keyed by the address: {topic}");
        let routed = device_topic(&sighting_for(Ipv4Addr::new(10, 1, 2, 3), None, None, None)).unwrap();
        let root = topics::protocols("ping", &["Device"]).unwrap();
        assert!(routed.starts_with(&format!("{root}/")), "{routed}");
        assert!(routed.contains("10_1_2_3"), "{routed}");
    }

    /// Identity is the MAC when there is one — the address only stands in for
    /// a host behind a router.
    #[test]
    fn identity_is_the_mac_not_the_address() {
        let a = sighting_for(Ipv4Addr::new(44, 44, 44, 152), Some("00:0A:92:01:56:A3"), None, None);
        let b = sighting_for(Ipv4Addr::new(44, 44, 44, 155), Some("00:0A:92:01:56:A3"), None, None);
        assert_eq!(a.device_id(), b.device_id(), "DHCP moving a box does not make it a new box");
        let routed = sighting_for(Ipv4Addr::new(10, 1, 2, 3), None, None, None);
        assert!(routed.device_id().contains("10.1.2.3"));
    }
}

/// This crate's own self test. PLAN-459.01.
pub mod self_test;
