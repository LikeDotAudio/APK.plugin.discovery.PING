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
//! Once a sweep ([`SWEEP_INTERVAL`]), one ICMP echo to each address on the
//! subnets this host sits on and to every neighbour already in the ARP table
//! ([`sweep`]), paced at [`SEND_GAP`]. What answers is connected. For each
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
//! APK.audio/System/Protocols/ping/Device/{ip}   ← one JSON document per host
//! ```
//!
//! NOT KEPT: QoS 0, retain clear, said when it changes and restated every
//! [`RESTATE`]. `rtt_ms` moves on every sweep, so it is carried but does not
//! count as a change. A host that misses [`MISSES_TO_GONE`] sweeps in a row is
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
use apkaudio_contracts::topics::sanitize_segment;
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Time between sweeps. Two missed sweeps is two minutes, inside the bench's
/// five-minute trust window.
pub const SWEEP_INTERVAL: Duration = Duration::from_secs(60);

/// Pause between echoes: at most 100 a second, so a /24 takes under three
/// seconds and never looks like a flood.
pub const SEND_GAP: Duration = Duration::from_millis(10);

/// How long to keep listening after the last echo of a round went out.
pub const REPLY_WINDOW: Duration = Duration::from_secs(2);

/// Rounds per sweep. The first asks everything; each later one asks again
/// only a host that was ALIVE LAST SWEEP and has not answered yet. A device on
/// Wi-Fi power save answers about one echo in three, and one echo a sweep lost
/// that coin toss most minutes — that is the case the retries are for.
///
/// AN ADDRESS NOBODY HAS EVER ANSWERED FROM GETS ONE ECHO AND ONE ARP A SWEEP,
/// not three of each. On this bench 234 of 252 addresses are empty, so retrying
/// them tripled the packets, the syscalls and the listening, every minute, to
/// learn nothing (PLAN-3319.01). A new box is still found on its first sweep by
/// the ARP who-has, which nothing on the segment can ignore and stay reachable.
pub const ROUNDS: usize = 3;

/// How often every live host's document is said again.
pub const RESTATE: Duration = Duration::from_secs(30);

/// Consecutive silent sweeps before a host is dropped.
pub const MISSES_TO_GONE: u32 = 2;

/// Hard ceiling on addresses per sweep, whatever the interfaces say.
pub const MAX_TARGETS: usize = 4096;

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
    document: String,
    /// The document without `rtt_ms` and `answered` — what decides whether
    /// there is news. Both move sweep to sweep on a flaky link.
    stable: String,
}

/// Every publish this agent makes: at most once, never retained, never stored.
fn say(mqtt_client: &rumqttc::Client, topic: impl Into<String>, payload: impl Into<Vec<u8>>) {
    let _ = mqtt_client.publish(topic.into(), rumqttc::QoS::AtMostOnce, false, payload.into());
}

fn device_topic(ip: Ipv4Addr) -> String {
    format!("APK.audio/System/Protocols/ping/Device/{}", sanitize_segment(&ip.to_string()))
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Blocking agent loop — run on a dedicated thread.
pub fn run_ping_agent(mqtt_host: &str, mqtt_port: u16) {
    let mut options = rumqttc::MqttOptions::new("apkaudio-ping", mqtt_host, mqtt_port);
    options.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        options.set_credentials(username, password);
    }
    let (mqtt_client, mut connection) = rumqttc::Client::new(options, 64);
    std::thread::spawn(move || {
        apkaudio_contracts::broker_backoff::drain(
            "ping",
            connection.iter(),
            |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
            |_| {},
        );
    });

    let socket = match icmp::IcmpSocket::open() {
        Ok(s) => s,
        Err(e) => {
            let why = format!("cannot open an ICMP socket ({e}) — needs CAP_NET_RAW");
            eprintln!("🛑 [PING] {why}");
            let state = state_of(AgentReport::unavailable("ping", &why));
            // Unkept, so the reason is restated for as long as it holds.
            loop {
                restate_state(&mqtt_client, &state);
                std::thread::sleep(RESTATE);
            }
        }
    };

    // ARP is the second hello; without it the sweep still runs on echo alone.
    let arp_socket = match arp::ArpSocket::open() {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("⚠️  [PING] no ARP socket ({e}) — echo only");
            None
        }
    };
    let state = state_of(AgentReport::listening("ping", "ICMP echo + ARP sweep"));
    let vendors = apkaudio_maclookup::MacVendors::start();
    let names = Resolver::start();
    let id = (std::process::id() & 0xFFFF) as u16;
    let mut hosts: HashMap<Ipv4Addr, Host> = HashMap::new();
    let mut last_sweep: Option<Instant> = None;
    let mut last_restate = Instant::now();

    loop {
        if last_sweep.is_none_or(|t| t.elapsed() >= SWEEP_INTERVAL) {
            last_sweep = Some(Instant::now());
            let arp = sweep::read_arp();
            let interfaces = sweep::interfaces();
            let mut targets = sweep::plan(&interfaces, &arp);
            targets.truncate(MAX_TARGETS);
            let links: HashMap<String, arp::Link> = interfaces
                .iter()
                .filter(|(name, ip, _)| !sweep::is_plumbing(name) && !ip.is_loopback())
                .filter_map(|(name, ip, _)| arp::Link::of(name, *ip).map(|l| (name.clone(), l)))
                .collect();
            let known: std::collections::HashSet<Ipv4Addr> = hosts.keys().copied().collect();
            let replies = ask(&socket, arp_socket.as_ref(), &links, id, &targets, &known);
            println!("🏓 [PING] {} of {} address(es) answered", replies.len(), targets.len());
            // Read AFTER the echoes: answering filled the neighbour table.
            let macs = sweep::macs(&sweep::read_arp());
            settle(&mqtt_client, &mut hosts, &targets, &replies, &macs, &vendors, &names);
            restate_state(&mqtt_client, &state);
        }
        if last_restate.elapsed() >= RESTATE {
            last_restate = Instant::now();
            for (ip, host) in &hosts {
                say(&mqtt_client, device_topic(*ip), host.document.clone());
            }
            restate_state(&mqtt_client, &state);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Ask every target, in up to [`ROUNDS`] rounds; returns who answered.
///
/// Each round sends one echo — and, for an address on a local subnet not yet
/// heard on ARP, one ARP who-has — to everything still silent, paced at
/// [`SEND_GAP`], then listens for [`REPLY_WINDOW`].
fn ask(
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

    for round in 0..ROUNDS {
        let pending = pending_for_round(targets, &heard, known, round);
        if pending.is_empty() {
            break;
        }
        for (i, target) in pending.iter().enumerate() {
            // Unique per round, so a late reply to round 1 is not credited to
            // whatever round 2 sent under the same number.
            let seq = (round * MAX_TARGETS + i) as u16;
            if icmp.send_echo(target.ip, id, seq).is_ok() {
                sent.insert(seq, (target.ip, Instant::now()));
            }
            let wants_arp = heard.get(&target.ip).is_none_or(|h| h.arp_mac.is_none());
            if let (Some(arp), Some(link), true) = (arp, links.get(&target.interface), wants_arp) {
                let _ = arp.ask(link, target.ip);
            }
            listen(icmp, arp, id, SEND_GAP, &sent, &asked, &mut heard);
        }
        listen(icmp, arp, id, REPLY_WINDOW, &sent, &asked, &mut heard);
    }
    heard
}

/// Who round `round` asks: everything not yet echo-answered on the first,
/// and after that only what is ALSO in `known` (alive last sweep). See [`ROUNDS`].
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
                    let h = heard.entry(*ip).or_default();
                    h.rtt_ms.get_or_insert(at.elapsed().as_secs_f64() * 1000.0);
                }
            }
            if let Some(a) = arp {
                while let Some((ip, mac)) = a.take() {
                    // Only answers to OUR question: the wire is full of other
                    // hosts' ARP traffic.
                    if asked.contains(&ip) {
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
        if let Some(old) = previous.filter(|h| h.device_id != sighting.device_id()) {
            apk_plugin_runner::presence::gone(&old.device_id);
        }
        apk_plugin_runner::presence::seen(&sighting, None);

        let mut body = serde_json::json!({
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
            "status": "reachable",
            "last_online": presence::ONLINE_NOW,
            "online_since": online_since,
            "presence_topic": sighting.topic().ok(),
        });
        let document = body.to_string();
        if let Some(map) = body.as_object_mut() {
            map.remove("rtt_ms");
            map.remove("answered");
        }
        let stable = body.to_string();
        if previous.map(|h| &h.stable) != Some(&stable) {
            say(mqtt_client, device_topic(target.ip), document.clone());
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
                document,
                stable,
            },
        );
    }

    // Silence. A host is dropped only after MISSES_TO_GONE sweeps in a row: one
    // lost echo on a busy switch is not a departure.
    let mut gone = Vec::new();
    for (ip, host) in hosts.iter_mut() {
        if !replies.contains_key(ip) {
            host.misses += 1;
            if host.misses >= MISSES_TO_GONE {
                gone.push(*ip);
            }
        }
    }
    for ip in gone {
        if let Some(host) = hosts.remove(&ip) {
            println!(
                "   ⌛ [PING] {ip} silent for {MISSES_TO_GONE} sweeps — dropped (was on {} {}, {:?} ms)",
                host.interface, host.subnet, host.rtt_ms
            );
            apk_plugin_runner::presence::gone(&host.device_id);
            names.forget(ip);
        }
    }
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

fn state_of(account: Result<AgentReport, apkaudio_contracts::topics::TopicError>) -> Vec<(String, Vec<u8>)> {
    match account.and_then(|a| a.publications()) {
        Ok(entries) => entries.into_iter().map(|(t, p, _retain)| (t, p)).collect(),
        Err(e) => {
            eprintln!("⚠️  [PING] agent state not published: {e}");
            Vec::new()
        }
    }
}

fn restate_state(mqtt_client: &rumqttc::Client, entries: &[(String, Vec<u8>)]) {
    for (topic, payload) in entries {
        say(mqtt_client, topic.clone(), payload.clone());
    }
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
    use super::*;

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

    /// The unkept policy, enforced rather than documented: one publish call in
    /// the crate, and it is `say`, at QoS 0 with retain clear.
    #[test]
    fn nothing_this_agent_publishes_is_kept() {
        let source = include_str!("lib.rs");
        let call = format!(".{}(", "publish");
        assert_eq!(source.matches(&call).count(), 1, "every publish must go through say()");
        assert!(source.contains(&format!("QoS::At{}Once, false", "Most")));
    }

    #[test]
    fn a_host_is_one_topic() {
        assert_eq!(device_topic(Ipv4Addr::new(44, 44, 44, 222)), "APK.audio/System/Protocols/ping/Device/44_44_44_222");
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
