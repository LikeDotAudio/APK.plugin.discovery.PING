// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! ARP "who-has" — the same hello one layer down.
//!
//! WHY A SECOND HELLO. An echo is easy to lose and easy to refuse: a device on
//! Wi-Fi power save answers one echo in three, and some instruments and
//! hardened hosts ignore ICMP entirely. Nothing on an Ethernet segment can
//! ignore ARP and stay reachable, so an ARP reply is the proof that a box is on
//! the wire NOW — which the kernel's neighbour table is not: its entries stay
//! "complete" for seconds after their owner has gone.
//!
//! Only for addresses on a subnet this host sits on; ARP does not cross a
//! router. Raw `AF_PACKET`, under the same `CAP_NET_RAW` the echo socket needs.

use std::io;
use std::net::Ipv4Addr;

const ETH_P_ARP: u16 = 0x0806;

/// One interface ARP can be asked on: its index, its MAC and its IPv4.
#[derive(Debug, Clone)]
pub struct Link {
    pub name: String,
    pub index: i32,
    pub mac: [u8; 6],
    pub ip: Ipv4Addr,
}

impl Link {
    /// Read index and MAC from sysfs — with host networking that is the
    /// host's own view of the interface.
    pub fn of(name: &str, ip: Ipv4Addr) -> Option<Link> {
        let base = format!("/sys/class/net/{name}");
        let index = std::fs::read_to_string(format!("{base}/ifindex")).ok()?.trim().parse().ok()?;
        let mac = parse_mac(std::fs::read_to_string(format!("{base}/address")).ok()?.trim())?;
        (mac != [0; 6]).then(|| Link { name: name.to_string(), index, mac, ip })
    }
}

pub fn parse_mac(text: &str) -> Option<[u8; 6]> {
    let parts: Vec<u8> = text.split(':').filter_map(|p| u8::from_str_radix(p, 16).ok()).collect();
    parts.try_into().ok()
}

pub fn format_mac(mac: &[u8]) -> String {
    mac.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// A raw socket that sees ARP and nothing else.
pub struct ArpSocket {
    pub fd: libc::c_int,
}

impl ArpSocket {
    pub fn open() -> io::Result<Self> {
        // SAFETY: plain socket(2); the fd is owned by the returned value.
        let fd = unsafe { libc::socket(libc::AF_PACKET, libc::SOCK_RAW, i32::from(ETH_P_ARP.to_be())) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(ArpSocket { fd })
    }

    pub fn ask(&self, link: &Link, target: Ipv4Addr) -> io::Result<()> {
        let frame = request(link.mac, link.ip, target);
        // SAFETY: zeroed sockaddr_ll is valid; fields set below.
        let mut to: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
        to.sll_family = libc::AF_PACKET as u16;
        to.sll_protocol = ETH_P_ARP.to_be();
        to.sll_ifindex = link.index;
        to.sll_halen = 6;
        to.sll_addr[..6].copy_from_slice(&[0xFF; 6]);
        // SAFETY: frame and to outlive the call.
        let n = unsafe {
            libc::sendto(
                self.fd,
                frame.as_ptr() as *const libc::c_void,
                frame.len(),
                0,
                &to as *const libc::sockaddr_ll as *const libc::sockaddr,
                std::mem::size_of::<libc::sockaddr_ll>() as libc::socklen_t,
            )
        };
        if n < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// One frame, without waiting: `Some((ip, mac))` for an ARP REPLY.
    pub fn take(&self) -> Option<(Ipv4Addr, String)> {
        let mut buf = [0u8; 128];
        // SAFETY: buf is valid for its length.
        let n = unsafe { libc::recv(self.fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len(), libc::MSG_DONTWAIT) };
        if n <= 0 {
            return None;
        }
        parse_reply(&buf[..n as usize])
    }
}

impl Drop for ArpSocket {
    fn drop(&mut self) {
        // SAFETY: the fd is ours and closed once.
        unsafe { libc::close(self.fd) };
    }
}

/// Ethernet broadcast + ARP request: who has `target`? tell `ip` at `mac`.
pub fn request(mac: [u8; 6], ip: Ipv4Addr, target: Ipv4Addr) -> Vec<u8> {
    let mut f = Vec::with_capacity(42);
    f.extend_from_slice(&[0xFF; 6]);
    f.extend_from_slice(&mac);
    f.extend_from_slice(&ETH_P_ARP.to_be_bytes());
    f.extend_from_slice(&[0, 1, 0x08, 0x00, 6, 4, 0, 1]); // Ethernet, IPv4, request
    f.extend_from_slice(&mac);
    f.extend_from_slice(&ip.octets());
    f.extend_from_slice(&[0; 6]);
    f.extend_from_slice(&target.octets());
    f
}

/// An ARP reply's sender: who answered, and from which hardware.
pub fn parse_reply(frame: &[u8]) -> Option<(Ipv4Addr, String)> {
    if frame.len() < 42 || u16::from_be_bytes([frame[12], frame[13]]) != ETH_P_ARP {
        return None;
    }
    let arp = &frame[14..];
    if u16::from_be_bytes([arp[6], arp[7]]) != 2 {
        return None;
    }
    let ip = Ipv4Addr::new(arp[14], arp[15], arp[16], arp[17]);
    Some((ip, format_mac(&arp[8..14])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_a_broadcast_who_has() {
        let f = request([0, 0x0A, 0x92, 1, 2, 3], Ipv4Addr::new(44, 44, 44, 166), Ipv4Addr::new(44, 44, 44, 172));
        assert_eq!(f.len(), 42);
        assert_eq!(&f[..6], &[0xFF; 6]);
        assert_eq!(&f[20..22], &[0, 1], "opcode request");
        assert_eq!(&f[38..42], &[44, 44, 44, 172]);
    }

    #[test]
    fn a_reply_names_its_sender_and_a_request_does_not_count() {
        let mut f = request([0, 0x30, 0xD3, 0x13, 0x25, 0x43], Ipv4Addr::new(44, 44, 44, 172), Ipv4Addr::new(44, 44, 44, 166));
        assert_eq!(parse_reply(&f), None, "a request is someone asking, not answering");
        f[21] = 2;
        assert_eq!(parse_reply(&f), Some((Ipv4Addr::new(44, 44, 44, 172), "00:30:D3:13:25:43".to_string())));
    }

    #[test]
    fn macs_parse_and_print() {
        assert_eq!(parse_mac("00:30:d3:13:25:43"), Some([0, 0x30, 0xD3, 0x13, 0x25, 0x43]));
        assert_eq!(format_mac(&[0, 0x30, 0xD3, 0x13, 0x25, 0x43]), "00:30:D3:13:25:43");
    }
}
