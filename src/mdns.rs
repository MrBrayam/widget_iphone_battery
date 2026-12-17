use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use tokio::net::UdpSocket;

const MDNS_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;

/// Builds a minimal mDNS query for `_apple-mobdev2._tcp.local` (PTR, unicast response requested).
fn build_mdns_query(service_labels: &[&str]) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);
    // DNS header: ID=0, Flags=0, QDCOUNT=1, ANCOUNT=0, NSCOUNT=0, ARCOUNT=0
    pkt.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    for label in service_labels {
        pkt.push(label.len() as u8);
        pkt.extend_from_slice(label.as_bytes());
    }
    pkt.push(0x00); // root terminator
    // QTYPE = PTR (12)
    pkt.extend_from_slice(&12u16.to_be_bytes());
    // QCLASS = IN (1) | QU bit (0x8000) so the iPhone replies directly to our ephemeral port!
    pkt.extend_from_slice(&(0x8001u16).to_be_bytes());
    pkt
}

/// Skips a DNS name (handling compression pointers) and returns the new offset + lowercase name.
fn read_dns_name(buf: &[u8], mut offset: usize) -> Option<(String, usize)> {
    let mut labels = Vec::new();
    let mut jumped = false;
    let mut next_offset = offset;
    let mut jumps = 0;

    loop {
        if offset >= buf.len() || jumps > 16 {
            return None;
        }
        let len = buf[offset];
        if len == 0 {
            if !jumped {
                next_offset = offset + 1;
            }
            break;
        } else if (len & 0xC0) == 0xC0 {
            if offset + 1 >= buf.len() {
                return None;
            }
            let ptr = (((len & 0x3F) as usize) << 8) | (buf[offset + 1] as usize);
            if !jumped {
                next_offset = offset + 2;
                jumped = true;
            }
            offset = ptr;
            jumps += 1;
        } else {
            let l = len as usize;
            offset += 1;
            if offset + l > buf.len() {
                return None;
            }
            if let Ok(s) = std::str::from_utf8(&buf[offset..offset + l]) {
                labels.push(s.to_ascii_lowercase());
            }
            offset += l;
        }
    }

    Some((labels.join("."), next_offset))
}

/// Extracts IPv4 `A` records from an mDNS response packet that mentions `_apple-mobdev2`.
fn parse_mdns_ipv4s(pkt: &[u8]) -> Vec<IpAddr> {
    if pkt.len() < 12 {
        return Vec::new();
    }
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;
    let nscount = u16::from_be_bytes([pkt[8], pkt[9]]) as usize;
    let arcount = u16::from_be_bytes([pkt[10], pkt[11]]) as usize;

    let mut offset = 12usize;
    for _ in 0..qdcount {
        let Some((_, next)) = read_dns_name(pkt, offset) else {
            return Vec::new();
        };
        offset = next + 4;
        if offset > pkt.len() {
            return Vec::new();
        }
    }

    let mut mentions_ios = false;
    let mut ips = Vec::new();
    let total_rr = ancount + nscount + arcount;

    for _ in 0..total_rr {
        let Some((name, next)) = read_dns_name(pkt, offset) else {
            break;
        };
        if name.contains("_apple-mobdev2") {
            mentions_ios = true;
        }
        if next + 10 > pkt.len() {
            break;
        }
        let rtype = u16::from_be_bytes([pkt[next], pkt[next + 1]]);
        let rdlen = u16::from_be_bytes([pkt[next + 8], pkt[next + 9]]) as usize;
        let rdata_start = next + 10;
        let rdata_end = rdata_start + rdlen;
        if rdata_end > pkt.len() {
            break;
        }

        if rtype == 1 && rdlen == 4 {
            // A record (IPv4)
            let ip = Ipv4Addr::new(
                pkt[rdata_start],
                pkt[rdata_start + 1],
                pkt[rdata_start + 2],
                pkt[rdata_start + 3],
            );
            if !ip.is_loopback() && !ip.is_unspecified() && !ips.contains(&IpAddr::V4(ip)) {
                ips.push(IpAddr::V4(ip));
            }
        } else if rtype == 12 {
            // PTR record
            if let Some((ptr_name, _)) = read_dns_name(pkt, rdata_start) {
                if ptr_name.contains("_apple-mobdev2") {
                    mentions_ios = true;
                }
            }
        }

        offset = rdata_end;
    }

    if mentions_ios { ips } else { Vec::new() }
}

/// Discovers iOS devices advertising `_apple-mobdev2._tcp.local` on the local Wi-Fi network.
pub async fn discover_ios_wifi_ips() -> Vec<IpAddr> {
    let Ok(socket) = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)).await else {
        return Vec::new();
    };
    let _ = socket.set_multicast_ttl_v4(255);

    let query = build_mdns_query(&["_apple-mobdev2", "_tcp", "local"]);
    let target = SocketAddr::V4(SocketAddrV4::new(MDNS_ADDR, MDNS_PORT));
    if socket.send_to(&query, target).await.is_err() {
        return Vec::new();
    }

    let mut found = Vec::new();
    let mut buf = [0u8; 2048];
    let deadline = tokio::time::Instant::now() + Duration::from_millis(750);

    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = deadline - now;
        match tokio::time::timeout(remaining, socket.recv_from(&mut buf)).await {
            Ok(Ok((n, src))) => {
                let parsed = parse_mdns_ipv4s(&buf[..n]);
                if !parsed.is_empty() {
                    for ip in parsed {
                        if !found.contains(&ip) {
                            found.push(ip);
                        }
                    }
                    // Also include sender IPv4 if it responded to _apple-mobdev2
                    if let IpAddr::V4(v4) = src.ip() {
                        let ip = IpAddr::V4(v4);
                        if !v4.is_loopback() && !found.contains(&ip) {
                            found.push(ip);
                        }
                    }
                }
            }
            _ => break,
        }
    }

    found
}
