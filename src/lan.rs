//! Services on the local network (DNS-SD over mDNS): your other devices (Your devices),
//! Chromecast and AirPlay speakers.
//!
//! Windows and Linux look with mdns-sd's own sockets. Android asks the system's mDNS
//! (NsdManager, src/android/nsd.rs): on Android 17 an app's own multicast socket hears
//! only what the device itself sends, so nothing else on the Wi-Fi is ever found.

use std::collections::HashMap;
use std::net::Ipv4Addr;

/// A service found and resolved.
#[derive(Clone, Debug)]
pub struct Found {
    /// "<instance>._<service>._tcp.local.", the instance escaped as mDNS names are.
    pub fullname: String,
    pub addrs: Vec<Ipv4Addr>,
    pub port: u16,
    /// TXT entries, keys lowercased.
    pub(crate) txt: HashMap<String, String>,
}

impl Found {
    pub fn txt(&self, key: &str) -> Option<&str> {
        self.txt.get(&key.to_ascii_lowercase()).map(String::as_str)
    }

    /// The address to reach it at: the lowest, so the same one each time.
    pub fn v4(&self) -> Option<Ipv4Addr> {
        self.addrs.iter().min().copied()
    }
}

#[derive(Clone, Debug)]
pub enum Seen {
    Resolved(Found),
    /// Gone, by full name.
    Removed(String),
}

/// `instance` as the first label of a full mDNS name.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn escape_instance(instance: &str) -> String {
    instance.replace('\\', "\\\\").replace('.', "\\.")
}

/// Looking for one kind of service (and, for Your devices, announcing this device as one).
/// Dropped, it stops.
pub struct Browser {
    #[cfg(not(target_os = "android"))]
    daemon: mdns_sd::ServiceDaemon,
    #[cfg(not(target_os = "android"))]
    rx: mdns_sd::Receiver<mdns_sd::ServiceEvent>,
    #[cfg(not(target_os = "android"))]
    service: String,
    /// Full names announced, said goodbye to on `leave`.
    #[cfg(not(target_os = "android"))]
    advertised: Vec<String>,
    #[cfg(target_os = "android")]
    id: i32,
    #[cfg(target_os = "android")]
    rx: tokio::sync::mpsc::UnboundedReceiver<Seen>,
    #[cfg(target_os = "android")]
    adverts: Vec<i32>,
}

/// Stops a browser from another thread (the setting turned off while it waits).
#[derive(Clone)]
pub struct Stopper {
    #[cfg(not(target_os = "android"))]
    daemon: mdns_sd::ServiceDaemon,
    #[cfg(target_os = "android")]
    id: i32,
}

impl Stopper {
    pub fn stop(&self) {
        #[cfg(not(target_os = "android"))]
        let _ = self.daemon.shutdown();
        #[cfg(target_os = "android")]
        crate::android::nsd::stop(self.id);
    }
}

impl Browser {
    /// Starts looking for `service` ("_googlecast._tcp.local.").
    pub fn new(service: &str) -> anyhow::Result<Self> {
        #[cfg(not(target_os = "android"))]
        {
            use anyhow::Context as _;
            let daemon = mdns_sd::ServiceDaemon::new().context("couldn't start mDNS")?;
            let rx = match daemon.browse(service) {
                Ok(rx) => rx,
                Err(e) => {
                    let _ = daemon.shutdown();
                    return Err(anyhow::Error::new(e).context("couldn't look on the network"));
                }
            };
            Ok(Self { daemon, rx, service: service.to_owned(), advertised: Vec::new() })
        }
        #[cfg(target_os = "android")]
        {
            let (id, rx) = crate::android::nsd::browse(service)?;
            Ok(Self { id, rx, adverts: Vec::new() })
        }
    }

    pub fn stopper(&self) -> Stopper {
        #[cfg(not(target_os = "android"))]
        return Stopper { daemon: self.daemon.clone() };
        #[cfg(target_os = "android")]
        return Stopper { id: self.id };
    }

    /// Announces this device as `instance` of the service looked for, on `port`, for as
    /// long as the browser runs.
    pub fn advertise(&mut self, instance: &str, port: u16, txt: &[(&str, &str)]) -> anyhow::Result<()> {
        #[cfg(not(target_os = "android"))]
        {
            use anyhow::Context as _;
            let info = mdns_sd::ServiceInfo::new(&self.service, instance, &format!("{instance}.local."), "", port, txt)?.enable_addr_auto();
            let fullname = info.get_fullname().to_owned();
            self.daemon.register(info).context("couldn't say so on the network")?;
            self.advertised.push(fullname);
            Ok(())
        }
        #[cfg(target_os = "android")]
        {
            let service = crate::android::nsd::service_of(self.id).unwrap_or_default();
            self.adverts.push(crate::android::nsd::register(&service, instance, port, txt)?);
            Ok(())
        }
    }

    /// Stops, first telling the network this device's announcements are gone, so others
    /// drop it at once.
    pub async fn leave(self) {
        #[cfg(not(target_os = "android"))]
        for fullname in &self.advertised {
            if let Ok(r) = self.daemon.unregister(fullname) {
                let _ = tokio::time::timeout(std::time::Duration::from_secs(1), r.recv_async()).await;
            }
        }
        // Android says goodbye itself when an announcement is withdrawn (on drop).
    }

    /// The next service found or gone; `None` once stopped. Blocks.
    pub fn recv(&mut self) -> Option<Seen> {
        #[cfg(not(target_os = "android"))]
        loop {
            if let Some(seen) = from_mdns(self.rx.recv().ok()?) {
                return Some(seen);
            }
        }
        #[cfg(target_os = "android")]
        self.rx.blocking_recv()
    }

    /// The next service found or gone; `None` once stopped.
    pub async fn recv_async(&mut self) -> Option<Seen> {
        #[cfg(not(target_os = "android"))]
        loop {
            if let Some(seen) = from_mdns(self.rx.recv_async().await.ok()?) {
                return Some(seen);
            }
        }
        #[cfg(target_os = "android")]
        self.rx.recv().await
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.stopper().stop();
        #[cfg(target_os = "android")]
        for id in self.adverts.drain(..) {
            crate::android::nsd::stop(id);
        }
    }
}

/// This device's address on the home network (the one its default route leaves from).
/// Nothing is sent: connecting a UDP socket only picks the route.
pub fn local_v4() -> Option<Ipv4Addr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// The addresses on this device's /24 that accept a connection on `port`, asked all at
/// once (under a second). For routers that keep mDNS from Wi-Fi devices: there, asking
/// each address directly is the only way to find anything. Only when asked for (the app
/// starting, Play on opening), never on a timer.
pub async fn sweep_async(port: u16) -> Vec<Ipv4Addr> {
    let Some(me) = local_v4() else { return Vec::new() };
    let [a, b, c, own] = me.octets();
    let mut set = tokio::task::JoinSet::new();
    for host in (1..=254u8).filter(|&h| h != own) {
        let ip = Ipv4Addr::new(a, b, c, host);
        set.spawn(async move {
            let open = tokio::time::timeout(std::time::Duration::from_millis(800), tokio::net::TcpStream::connect((ip, port))).await;
            matches!(open, Ok(Ok(_))).then_some(ip)
        });
    }
    let mut found = Vec::new();
    while let Some(r) = set.join_next().await {
        if let Ok(Some(ip)) = r {
            found.push(ip);
        }
    }
    found.sort();
    found
}

/// `sweep_async`, from a thread of its own.
pub fn sweep(port: u16) -> Vec<Ipv4Addr> {
    match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt.block_on(sweep_async(port)),
        Err(_) => Vec::new(),
    }
}

#[cfg(not(target_os = "android"))]
fn from_mdns(event: mdns_sd::ServiceEvent) -> Option<Seen> {
    match event {
        mdns_sd::ServiceEvent::ServiceResolved(s) => Some(Seen::Resolved(Found {
            fullname: s.fullname.clone(),
            addrs: s.get_addresses_v4().into_iter().collect(),
            port: s.port,
            txt: s.txt_properties.iter().map(|p| (p.key().to_ascii_lowercase(), p.val_str().to_owned())).collect(),
        })),
        mdns_sd::ServiceEvent::ServiceRemoved(_, fullname) => Some(Seen::Removed(fullname)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_escaped_instance_reads_back_whole() {
        let full = format!("{}._raop._tcp.local.", escape_instance("AABBCC@Kitchen v2.1 \\ den"));
        assert_eq!(mdns_sd::instance_name_unescaped(&full), "AABBCC@Kitchen v2.1 \\ den");
    }

    #[test]
    fn txt_keys_are_found_whatever_their_case() {
        let f = Found { fullname: "x._a._tcp.local.".into(), addrs: vec![Ipv4Addr::new(192, 168, 0, 9), Ipv4Addr::new(10, 0, 0, 2)], port: 1, txt: [("fn".to_owned(), "Den".to_owned())].into() };
        assert_eq!(f.txt("FN"), Some("Den"));
        assert_eq!(f.v4(), Some(Ipv4Addr::new(10, 0, 0, 2)));
    }
}
