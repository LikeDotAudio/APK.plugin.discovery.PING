// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! ICMP echo — "hello, are you there?" — and nothing else.
//!
//! One echo request per address, the same packet `ping` sends. No port is
//! touched, no service is asked anything, and a host that does not answer is
//! simply not listed. That is the whole of this agent's intrusion.
//!
//! RAW, BECAUSE THIS HOST FORBIDS THE OTHER KIND. Linux offers an unprivileged
//! ICMP datagram socket, but only to groups inside
//! `net.ipv4.ping_group_range`, and this bench ships `1 0` — nobody. So the
//! socket is `SOCK_RAW`, which needs `CAP_NET_RAW`: a file capability on the
//! binary and a `cap_add` in compose, exactly as `apk-milan` does it.

use std::io;
use std::net::Ipv4Addr;
use std::time::Duration;

const ECHO_REQUEST: u8 = 8;
const ECHO_REPLY: u8 = 0;

/// What rides in the echo body. Purely courtesy: anyone capturing the bench
/// sees who is asking and why.
pub const PAYLOAD: &[u8] = b"APK.audio hello?";

/// A raw ICMPv4 socket.
pub struct IcmpSocket {
    fd: libc::c_int,
}

impl IcmpSocket {
    pub fn open() -> io::Result<Self> {
        // SAFETY: plain socket(2); the fd is owned by the returned value.
        let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_RAW, libc::IPPROTO_ICMP) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(IcmpSocket { fd })
    }

    pub fn fd(&self) -> libc::c_int {
        self.fd
    }

    pub fn send_echo(&self, to: Ipv4Addr, id: u16, seq: u16) -> io::Result<()> {
        let packet = echo_request(id, seq);
        let addr = libc::sockaddr_in {
            sin_family: libc::AF_INET as libc::sa_family_t,
            sin_port: 0,
            sin_addr: libc::in_addr { s_addr: u32::from_ne_bytes(to.octets()) },
            sin_zero: [0; 8],
        };
        // SAFETY: packet and addr outlive the call; lengths are theirs.
        let sent = unsafe {
            libc::sendto(
                self.fd,
                packet.as_ptr() as *const libc::c_void,
                packet.len(),
                0,
                &addr as *const libc::sockaddr_in as *const libc::sockaddr,
                std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            )
        };
        if sent < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// Wait up to `timeout` for one packet and return it if it is a reply to
    /// OUR echo (`id`). `Ok(None)` covers both a quiet wire and someone else's
    /// ICMP — a raw socket hears all of it.
    pub fn recv_reply(&self, id: u16, timeout: Duration) -> io::Result<Option<(Ipv4Addr, u16)>> {
        let mut pfd = libc::pollfd { fd: self.fd, events: libc::POLLIN, revents: 0 };
        // SAFETY: one pollfd, owned here.
        let ready = unsafe { libc::poll(&mut pfd, 1, timeout.as_millis().min(i32::MAX as u128) as i32) };
        if ready < 0 {
            let e = io::Error::last_os_error();
            return if e.kind() == io::ErrorKind::Interrupted { Ok(None) } else { Err(e) };
        }
        if ready == 0 {
            return Ok(None);
        }
        let mut buf = [0u8; 1500];
        // SAFETY: buf is valid for its length.
        let n = unsafe { libc::recv(self.fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len(), libc::MSG_DONTWAIT) };
        if n < 0 {
            let e = io::Error::last_os_error();
            return if e.kind() == io::ErrorKind::WouldBlock { Ok(None) } else { Err(e) };
        }
        Ok(parse_reply(&buf[..n as usize], id))
    }
}

impl Drop for IcmpSocket {
    fn drop(&mut self) {
        // SAFETY: the fd is ours and closed once.
        unsafe { libc::close(self.fd) };
    }
}

/// An echo request: type 8, code 0, checksum, identifier, sequence, payload.
pub fn echo_request(id: u16, seq: u16) -> Vec<u8> {
    let mut p = Vec::with_capacity(8 + PAYLOAD.len());
    p.extend_from_slice(&[ECHO_REQUEST, 0, 0, 0]);
    p.extend_from_slice(&id.to_be_bytes());
    p.extend_from_slice(&seq.to_be_bytes());
    p.extend_from_slice(PAYLOAD);
    let sum = checksum(&p);
    p[2..4].copy_from_slice(&sum.to_be_bytes());
    p
}

/// The Internet checksum (RFC 1071).
pub fn checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    for chunk in data.chunks(2) {
        let word = if chunk.len() == 2 { u16::from_be_bytes([chunk[0], chunk[1]]) } else { u16::from(chunk[0]) << 8 };
        sum += u32::from(word);
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// A raw IPv4 socket hands up the IP header too. Returns (source, sequence)
/// when this is an echo REPLY carrying our identifier.
pub fn parse_reply(packet: &[u8], id: u16) -> Option<(Ipv4Addr, u16)> {
    if packet.len() < 20 || packet[0] >> 4 != 4 {
        return None;
    }
    let ihl = usize::from(packet[0] & 0x0F) * 4;
    let icmp = packet.get(ihl..)?;
    if icmp.len() < 8 || icmp[0] != ECHO_REPLY || icmp[1] != 0 {
        return None;
    }
    if u16::from_be_bytes([icmp[4], icmp[5]]) != id {
        return None;
    }
    let source = Ipv4Addr::new(packet[12], packet[13], packet[14], packet[15]);
    Some((source, u16::from_be_bytes([icmp[6], icmp[7]])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_checksums_to_zero() {
        // A packet that includes its own checksum sums to all-ones, whose
        // complement is zero — the receiver's check.
        assert_eq!(checksum(&echo_request(0x1234, 7)), 0);
    }

    #[test]
    fn a_reply_to_us_is_read_and_one_to_someone_else_is_not() {
        let mut ip = vec![0x45, 0, 0, 0, 0, 0, 0, 0, 64, 1, 0, 0, 44, 44, 44, 152, 44, 44, 44, 10];
        let mut icmp = echo_request(0x1234, 9);
        icmp[0] = ECHO_REPLY;
        ip.extend_from_slice(&icmp);
        assert_eq!(parse_reply(&ip, 0x1234), Some((Ipv4Addr::new(44, 44, 44, 152), 9)));
        assert_eq!(parse_reply(&ip, 0x9999), None, "another pinger's reply");

        let request_seen_on_the_wire = {
            let mut p = ip.clone();
            p[20] = ECHO_REQUEST;
            p
        };
        assert_eq!(parse_reply(&request_seen_on_the_wire, 0x1234), None);
    }
}
