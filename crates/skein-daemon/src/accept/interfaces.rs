//! This computer's IP addresses, for the user to pick one to listen on
//! (#1210).

use std::net::IpAddr;

use skein_proto::accept::LocalAddress;

/// Reads the addresses of the interfaces that are up. Blocks. Names are the
/// friendly ones on Windows ("Tailscale").
#[must_use]
pub fn local_addresses() -> Vec<LocalAddress> {
    let interfaces = match if_addrs::get_if_addrs() {
        Ok(interfaces) => interfaces,
        Err(e) => {
            tracing::warn!(error = %e, "cannot list the network interfaces");
            return Vec::new();
        }
    };
    usable(
        interfaces
            .into_iter()
            .filter(if_addrs::Interface::is_oper_up)
            .map(|i| {
                let ip = i.ip();
                (i.name, ip)
            }),
    )
}

/// Drops what another machine cannot use, dedupes, and sorts IPv4 first, then
/// by interface and address.
fn usable(entries: impl IntoIterator<Item = (String, IpAddr)>) -> Vec<LocalAddress> {
    let mut kept: Vec<(bool, String, IpAddr)> = entries
        .into_iter()
        .filter(|(_, ip)| reachable(*ip))
        .map(|(name, ip)| (ip.is_ipv6(), name, ip))
        .collect();
    kept.sort();
    kept.dedup();
    kept.into_iter()
        .map(|(_, interface, ip)| LocalAddress {
            address: ip.to_string(),
            interface,
        })
        .collect()
}

fn reachable(ip: IpAddr) -> bool {
    let link_local = match ip {
        IpAddr::V4(v4) => v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_unicast_link_local(),
    };
    !(link_local || ip.is_loopback() || ip.is_unspecified() || ip.is_multicast())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(entries: &[(&str, &str)]) -> Vec<(String, String)> {
        usable(
            entries
                .iter()
                .map(|(name, ip)| ((*name).to_owned(), ip.parse().unwrap())),
        )
        .into_iter()
        .map(|a| (a.interface, a.address))
        .collect()
    }

    #[test]
    fn leaves_out_what_no_other_machine_can_use() {
        let none = run(&[
            ("lo", "127.0.0.1"),
            ("lo", "::1"),
            ("a", "0.0.0.0"),
            ("a", "::"),
            ("a", "224.0.0.1"),
            ("a", "ff02::1"),
            ("a", "169.254.3.4"),
            ("a", "fe80::1"),
        ]);
        assert!(none.is_empty(), "{none:?}");
    }

    #[test]
    fn dedupes_and_sorts_ipv4_first_then_interface_then_address() {
        let got = run(&[
            ("a", "2001:db8::1"),
            ("b", "10.0.0.2"),
            ("a", "192.168.1.9"),
            ("a", "192.168.1.10"),
            ("b", "10.0.0.2"),
            ("a", "fd00::1"),
        ]);
        let want = [
            ("a", "192.168.1.9"),
            ("a", "192.168.1.10"),
            ("b", "10.0.0.2"),
            ("a", "2001:db8::1"),
            ("a", "fd00::1"),
        ]
        .map(|(i, a)| (i.to_owned(), a.to_owned()));
        assert_eq!(got, want);
    }
}
