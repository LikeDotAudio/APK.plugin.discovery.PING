// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Which addresses a sweep asks, and what the neighbour table says about them.
//!
//! Two sources, on purpose:
//!
//! * **The subnets this host sits on.** Every address in each, so a box that
//!   announces nothing — a GPIB gateway, a switch, a laptop — is found anyway.
//!   A subnet wider than `widest_prefix` (config.ini, /22 today) is narrowed to the /24 around this host's own
//!   address: sweeping a /16 is 65,000 hellos to find the handful of things
//!   on the bench, and that is no longer gentle.
//! * **Every complete entry in the ARP table.** Something this host has
//!   already exchanged frames with is connected by definition, even when it
//!   sits outside the swept range. Those are asked too.
//!
//! Container and virtual-bridge interfaces are never swept: the addresses
//! behind `docker0` and a `veth` are this node's own plumbing.

use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;

/// One address to ask, and where it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub ip: Ipv4Addr,
    pub interface: String,
    /// `44.44.44.0/24`, or `arp` for an address only the ARP table named.
    pub subnet: String,
}

/// One interface address: `(name, address, netmask)`.
pub type InterfaceAddr = (String, Ipv4Addr, Ipv4Addr);

/// Interfaces that are this node's own container plumbing.
pub fn is_plumbing(name: &str) -> bool {
    name == "lo"
        || ["docker", "br-", "veth", "virbr", "cni", "flannel", "vxlan", "kube"]
            .iter()
            .any(|p| name.starts_with(p))
}

/// Every address to ask, deduplicated, own addresses excluded, ordered. A
/// subnet wider than `widest_prefix` is narrowed to the host's /24.
pub fn plan(interfaces: &[InterfaceAddr], arp: &[ArpEntry], widest_prefix: u32) -> Vec<Target> {
    let own: Vec<Ipv4Addr> = interfaces.iter().map(|(_, ip, _)| *ip).collect();
    let mut out: BTreeMap<Ipv4Addr, Target> = BTreeMap::new();

    for (name, ip, mask) in interfaces {
        if is_plumbing(name) || ip.is_loopback() {
            continue;
        }
        let mut prefix = u32::from(*mask).count_ones();
        if prefix < widest_prefix {
            prefix = 24;
        }
        if prefix >= 31 {
            continue; // point-to-point: nothing to sweep
        }
        let mask = u32::MAX << (32 - prefix);
        let network = u32::from(*ip) & mask;
        let broadcast = network | !mask;
        let subnet = format!("{}/{prefix}", Ipv4Addr::from(network));
        for n in (network + 1)..broadcast {
            let addr = Ipv4Addr::from(n);
            if !own.contains(&addr) {
                out.entry(addr).or_insert_with(|| Target { ip: addr, interface: name.clone(), subnet: subnet.clone() });
            }
        }
    }

    for entry in arp {
        if is_plumbing(&entry.interface) || own.contains(&entry.ip) {
            continue;
        }
        out.entry(entry.ip).or_insert_with(|| Target {
            ip: entry.ip,
            interface: entry.interface.clone(),
            subnet: "arp".to_string(),
        });
    }
    out.into_values().collect()
}

/// One complete neighbour-table entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArpEntry {
    pub ip: Ipv4Addr,
    pub mac: String,
    pub interface: String,
}

/// Parse `/proc/net/arp`. Complete entries only (flags `0x2`): an incomplete
/// one is this host ASKING, not a neighbour answering.
pub fn parse_arp(content: &str) -> Vec<ArpEntry> {
    content
        .lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            let (ip, flags, mac, iface) = (f.first()?, f.get(2)?, f.get(3)?, f.get(5)?);
            let flags = u32::from_str_radix(flags.trim_start_matches("0x"), 16).ok()?;
            if flags & 0x2 == 0 || *mac == "00:00:00:00:00:00" {
                return None;
            }
            Some(ArpEntry { ip: ip.parse().ok()?, mac: mac.to_uppercase(), interface: iface.to_string() })
        })
        .collect()
}

pub fn read_arp() -> Vec<ArpEntry> {
    std::fs::read_to_string("/proc/net/arp").map(|c| parse_arp(&c)).unwrap_or_default()
}

/// `ip -> MAC`, for joining replies to the hardware that sent them.
pub fn macs(arp: &[ArpEntry]) -> HashMap<Ipv4Addr, String> {
    arp.iter().map(|e| (e.ip, e.mac.clone())).collect()
}

/// The IPv4 interfaces of this host.
pub fn interfaces() -> Vec<InterfaceAddr> {
    if_addrs::get_if_addrs()
        .map(|all| {
            all.into_iter()
                .filter_map(|i| match i.addr {
                    if_addrs::IfAddr::V4(v4) => Some((i.name, v4.ip, v4.netmask)),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iface(name: &str, ip: [u8; 4], mask: [u8; 4]) -> InterfaceAddr {
        (name.to_string(), Ipv4Addr::from(ip), Ipv4Addr::from(mask))
    }

    #[test]
    fn a_24_is_swept_whole_without_this_host_or_the_edges() {
        let t = plan(&[iface("enp12s0", [44, 44, 44, 10], [255, 255, 255, 0])], &[], 22);
        assert_eq!(t.len(), 253);
        assert!(!t.iter().any(|t| t.ip == Ipv4Addr::new(44, 44, 44, 10)));
        assert_eq!(t[0].ip, Ipv4Addr::new(44, 44, 44, 1));
        assert_eq!(t[0].subnet, "44.44.44.0/24");
    }

    #[test]
    fn a_wide_subnet_is_narrowed_to_the_hosts_24() {
        let t = plan(&[iface("wlp13s0", [169, 254, 7, 9], [255, 255, 0, 0])], &[], 22);
        assert_eq!(t.len(), 253);
        assert!(t.iter().all(|t| t.subnet == "169.254.7.0/24"));
    }

    #[test]
    fn container_plumbing_is_never_swept() {
        let t = plan(
            &[iface("docker0", [172, 17, 0, 1], [255, 255, 0, 0]), iface("veth12ab", [10, 0, 0, 1], [255, 255, 255, 0])],
            &[],
            22,
        );
        assert!(t.is_empty());
    }

    #[test]
    fn a_neighbour_outside_the_sweep_is_still_asked() {
        let arp = parse_arp(
            "IP address       HW type     Flags       HW address            Mask     Device\n\
             10.9.8.7         0x1         0x2         00:0a:92:01:56:a3     *        enp12s0\n\
             10.9.8.8         0x1         0x0         00:00:00:00:00:00     *        enp12s0\n\
             172.17.0.2       0x1         0x2         02:42:ac:11:00:02     *        docker0\n",
        );
        assert_eq!(arp.len(), 2, "the incomplete entry is dropped");
        assert_eq!(arp[0].mac, "00:0A:92:01:56:A3");
        let t = plan(&[], &arp, 22);
        assert_eq!(t, vec![Target { ip: Ipv4Addr::new(10, 9, 8, 7), interface: "enp12s0".into(), subnet: "arp".into() }]);
    }
}
