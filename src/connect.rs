//! Your other devices ("Connect"): the app on each phone, tablet or computer signed in
//! to the same YouTube account, on the same network, sees what the others play, works
//! them as a remote, and moves playback from one to another.
//!
//! No server: each copy listens on a port of its own and says so on the network (mDNS,
//! `_ytmrs-connect._tcp`), with a tag made from the account's private id (see
//! `Session::datasync`). Copies with the same tag connect (the one with the lower id
//! dials, so a pair makes one connection) over a WebSocket, and each proves it knows the
//! account's id before anything else is said: the tag alone, which anyone on the network
//! can read, isn't enough. Audio never goes between them; each plays from YouTube.
//!
//! The connections live on the backend's tokio runtime; the UI talks to them through
//! channels and is woken when something arrives (see `ui/connect.rs`).

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, Sender, unbounded};
use futures_util::{SinkExt, StreamExt};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use crate::model::Track;

const SERVICE: &str = "_ytmrs-connect._tcp.local.";
/// The port each device listens on, for the others to find it by asking directly.
const PORT: u16 = 47130;
/// How long the other side has to say who it is and prove it.
const HANDSHAKE: Duration = Duration::from_secs(10);
/// A connection that hears nothing for this long is gone (each side pings every 20 s).
const SILENT: Duration = Duration::from_secs(60);

/// Where a device is: the song it's on, whether it plays, and how far in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub track: Option<Track>,
    pub playing: bool,
    /// Milliseconds into the song when this was sent.
    pub pos: u64,
    /// The device this one is a remote for, when it plays nothing itself but controls
    /// what plays there: a device that was its remote too follows it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// Its volume, 0–1 (none from a remote).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<f32>,
    #[serde(default)]
    pub repeat: Loop,
    #[serde(default)]
    pub shuffle: bool,
}

/// Repeat, as devices say it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Loop {
    #[default]
    Off,
    All,
    One,
}

/// A device's queue: its songs, the one it's on, and with shuffle on, the songs' order
/// to go back to when it's off.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayQueue {
    pub tracks: Vec<Track>,
    pub index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
}

/// The most songs a queue sent between devices keeps.
const MAX_QUEUE: usize = 5000;

/// Playback moving to another device: its queue, where in it, and how far into the song.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Handoff {
    pub queue: Vec<Track>,
    pub index: usize,
    pub pos: u64,
    pub playing: bool,
    /// A song picked on a remote for the device, rather than playback moving there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub picked: bool,
}

/// What a remote asks the device playing to do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "lowercase")]
pub enum Cmd {
    Toggle,
    /// Stop playing here: playback moved on to another device.
    Pause,
    Volume { v: f32 },
    /// Shuffle on or off.
    Shuffle,
    Repeat { mode: Loop },
    Next,
    Prev,
    Seek { pos: u64 },
}

/// What kind of device it is, for its icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Phone,
    Tablet,
    Computer,
}

#[derive(Debug)]
pub enum Event {
    /// Another of your devices connected.
    Joined { id: String, name: String, kind: Kind },
    Left { id: String },
    /// Where it is; `Instant` is when (here) it was at `state.pos`.
    State { id: String, state: Box<State>, at: Instant },
    Cmd { id: String, cmd: Cmd },
    /// It wants what plays here to move to it.
    Take { id: String },
    /// Playback moved here from it.
    Handoff { id: String, handoff: Handoff },
    /// Its queue, as it changed.
    Queue { id: String, queue: Box<PlayQueue> },
    /// A remote changed the queue here: it's to be this, the song playing going on.
    Edit { id: String, queue: Box<PlayQueue> },
    /// Connect can't run: signed out, or the network refused it. A reason for the log.
    Off(String),
}

/// What goes over a connection.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Msg {
    Hello { id: String, name: String, kind: Kind, nonce: String },
    Proof { proof: String },
    State(Box<State>),
    Cmd { cmd: Cmd },
    Take,
    Handoff(Handoff),
    Queue(Box<PlayQueue>),
    Edit(Box<PlayQueue>),
}

enum Out {
    All(String),
    To(String, String),
    /// Look around the home network for the others directly (Play on opened).
    Sweep,
}

/// The running Connect: dropping it stops it, and this device leaves the others' lists.
pub struct Connect {
    out: mpsc::UnboundedSender<Out>,
    events: Receiver<Event>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}

impl Connect {
    pub fn start(backend: &crate::backend::Backend, name: String, kind: Kind) -> Connect {
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = unbounded();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let api = backend.api();
        let wake = backend.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || wake.wake());
        backend.spawn(async move {
            let me = Me { id: uuid::Uuid::new_v4().simple().to_string(), name, kind };
            let events = Events { tx: ev_tx, wake };
            if let Err(e) = run(api, me, out_rx, stop_rx, &events).await {
                log::info!("connect: {e:#}");
                events.send(Event::Off(format!("{e:#}")));
            }
        });
        Connect { out: out_tx, events: ev_rx, stop: Some(stop_tx) }
    }

    /// Looks for your other devices by asking each address on the home network directly:
    /// routers that keep mDNS from Wi-Fi devices hide them otherwise. At most every 20 s.
    pub fn sweep(&self) {
        let _ = self.out.send(Out::Sweep);
    }

    pub fn try_recv(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    fn send(&self, to: Option<&str>, msg: &Msg) {
        let Ok(text) = serde_json::to_string(msg) else { return };
        let _ = self.out.send(match to {
            Some(id) => Out::To(id.to_owned(), text),
            None => Out::All(text),
        });
    }

    /// Tell every device where this one is; `to` only that one.
    pub fn send_state(&self, to: Option<&str>, state: &State) {
        self.send(to, &Msg::State(Box::new(state.clone())));
    }

    pub fn command(&self, to: &str, cmd: Cmd) {
        self.send(Some(to), &Msg::Cmd { cmd });
    }

    /// Ask `to` to move what it plays here.
    pub fn take(&self, to: &str) {
        self.send(Some(to), &Msg::Take);
    }

    /// Move what plays here to `to`.
    pub fn hand_off(&self, to: &str, handoff: Handoff) {
        self.send(Some(to), &Msg::Handoff(handoff));
    }

    /// Tell every device (`to`: only that one) the queue here.
    pub fn send_queue(&self, to: Option<&str>, queue: &PlayQueue) {
        self.send(to, &Msg::Queue(Box::new(queue.clone())));
    }

    /// As a remote: change the queue on `to`, which plays.
    pub fn edit(&self, to: &str, queue: &PlayQueue) {
        self.send(Some(to), &Msg::Edit(Box::new(queue.clone())));
    }
}

impl Drop for Connect {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

struct Me {
    id: String,
    name: String,
    kind: Kind,
}

#[derive(Clone)]
struct Events {
    tx: Sender<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Events {
    fn send(&self, e: Event) {
        let _ = self.tx.send(e);
        (self.wake)();
    }
}

/// What the account's private id gives: the tag said on the network, and the key
/// devices prove themselves with. Neither gives the id back.
#[derive(Clone)]
struct Account {
    tag: String,
    key: [u8; 32],
}

impl Account {
    fn new(datasync: &str) -> Self {
        let hash = |label: &str| -> [u8; 32] { Sha256::new().chain_update(label).chain_update(datasync).finalize().into() };
        let tag = hex(&hash("ytm-rs connect tag\n")[..10]);
        Self { tag, key: hash("ytm-rs connect key\n") }
    }

    /// The proof that `id` knows the account, for the side that sent `nonce`.
    fn proof(&self, nonce: &str, id: &str) -> String {
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&self.key).expect("any key length");
        mac.update(nonce.as_bytes());
        mac.update(b"\n");
        mac.update(id.as_bytes());
        hex(&mac.finalize().into_bytes())
    }

    fn checks(&self, proof: &str, nonce: &str, id: &str) -> bool {
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&self.key).expect("any key length");
        mac.update(nonce.as_bytes());
        mac.update(b"\n");
        mac.update(id.as_bytes());
        unhex(proof).is_some_and(|p| mac.verify_slice(&p).is_ok())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    s.len().is_multiple_of(2).then_some(())?;
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// A connection's news for the main loop.
enum Conn {
    /// It proved itself: messages for it go to `tx`.
    Up { id: String, name: String, kind: Kind, tx: mpsc::UnboundedSender<String>, serial: u64 },
    Down { id: String, serial: u64 },
    /// The connection is gone, whoever it was (or wasn't) with.
    Ended { serial: u64 },
    Msg { id: String, msg: Msg, at: Instant },
}

async fn run(api: Arc<crate::ytmapi::Api>, me: Me, out: mpsc::UnboundedReceiver<Out>, stop: tokio::sync::oneshot::Receiver<()>, events: &Events) -> Result<()> {
    let Some(datasync) = api.account_key().await.context("couldn't read the account")? else { bail!("signed out") };
    serve(Account::new(&datasync), me, out, stop, events).await
}

async fn serve(account: Account, me: Me, mut out: mpsc::UnboundedReceiver<Out>, mut stop: tokio::sync::oneshot::Receiver<()>, events: &Events) -> Result<()> {
    // A fixed port, so the others can find this device by asking each address directly;
    // any free one if it's taken (they still find it through mDNS).
    let listener = match TcpListener::bind((IpAddr::from([0, 0, 0, 0]), PORT)).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind((IpAddr::from([0, 0, 0, 0]), 0)).await.context("couldn't listen")?,
    };
    let port = listener.local_addr()?.port();
    let mut found = crate::lan::Browser::new(SERVICE)?;
    found.advertise(&me.id, port, &[("v", "1"), ("id", me.id.as_str()), ("acct", account.tag.as_str())])?;
    log::info!("connect: on port {port}, as {}, account {}", me.id, &account.tag[..4]);
    let me = Arc::new(me);
    let (conn_tx, mut conn_rx) = mpsc::unbounded_channel::<Conn>();
    let mut peers: HashMap<String, (mpsc::UnboundedSender<String>, u64)> = HashMap::new();
    let mut dialing: HashSet<String> = HashSet::new();
    let mut serial = 0u64;
    // Each connection's address, while it lasts: those aren't asked again by a sweep.
    let mut live: HashMap<u64, IpAddr> = HashMap::new();
    let (swept_tx, mut swept_rx) = mpsc::unbounded_channel::<Vec<std::net::Ipv4Addr>>();
    let sweep = |tx: mpsc::UnboundedSender<Vec<std::net::Ipv4Addr>>| {
        tokio::spawn(async move {
            let _ = tx.send(crate::lan::sweep_async(PORT).await);
        });
    };
    sweep(swept_tx.clone());
    let mut swept_at = Instant::now();
    let result = loop {
        tokio::select! {
            _ = &mut stop => break Ok(()),
            accepted = listener.accept() => {
                let Ok((stream, from)) = accepted else { continue };
                serial += 1;
                live.insert(serial, from.ip());
                tokio::spawn(connection(Stream::Accepted(stream), me.clone(), account.clone(), conn_tx.clone(), serial));
            }
            event = found.recv_async() => {
                let Some(event) = event else { break Ok(()) };
                let crate::lan::Seen::Resolved(s) = event else { continue };
                let (Some(id), Some(tag)) = (s.txt("id"), s.txt("acct")) else { continue };
                if id != me.id {
                    log::info!("connect: found {id} at {:?}:{}{}", s.addrs, s.port, if tag == account.tag { "" } else { " (another account)" });
                }
                // Ours, someone else's, or one already talked to. The lower id dials.
                if tag != account.tag || id == me.id || me.id.as_str() > id || peers.contains_key(id) || dialing.contains(id) {
                    continue;
                }
                let Some(ip) = s.v4() else { continue };
                dialing.insert(id.to_owned());
                serial += 1;
                live.insert(serial, IpAddr::V4(ip));
                tokio::spawn(connection(Stream::Dial(SocketAddr::new(IpAddr::V4(ip), s.port), Some(id.to_owned())), me.clone(), account.clone(), conn_tx.clone(), serial));
            }
            Some(ips) = swept_rx.recv() => {
                for ip in ips {
                    let ip = IpAddr::V4(ip);
                    if live.values().any(|l| *l == ip) {
                        continue;
                    }
                    serial += 1;
                    live.insert(serial, ip);
                    tokio::spawn(connection(Stream::Dial(SocketAddr::new(ip, PORT), None), me.clone(), account.clone(), conn_tx.clone(), serial));
                }
            }
            Some(news) = conn_rx.recv() => match news {
                Conn::Up { id, name, kind, tx, serial } => {
                    dialing.remove(&id);
                    // Already connected the other way: the first stays.
                    if peers.contains_key(&id) {
                        continue;
                    }
                    log::info!("connect: {name} ({kind:?}) connected");
                    peers.insert(id.clone(), (tx, serial));
                    events.send(Event::Joined { id, name, kind });
                }
                Conn::Ended { serial } => {
                    live.remove(&serial);
                }
                Conn::Down { id, serial } => {
                    dialing.remove(&id);
                    if peers.get(&id).is_some_and(|(_, s)| *s == serial) {
                        peers.remove(&id);
                        events.send(Event::Left { id });
                    }
                }
                Conn::Msg { id, msg, at } => match msg {
                    Msg::State(state) => events.send(Event::State { id, state: Box::new(checked_state(*state)), at }),
                    Msg::Cmd { cmd } => events.send(Event::Cmd { id, cmd }),
                    Msg::Take => events.send(Event::Take { id }),
                    Msg::Handoff(h) => {
                        if let Some(handoff) = checked_handoff(h) {
                            events.send(Event::Handoff { id, handoff });
                        }
                    }
                    Msg::Queue(q) => {
                        if let Some(queue) = checked_queue(*q) {
                            events.send(Event::Queue { id, queue: Box::new(queue) });
                        }
                    }
                    Msg::Edit(q) => {
                        if let Some(queue) = checked_queue(*q) {
                            events.send(Event::Edit { id, queue: Box::new(queue) });
                        }
                    }
                    Msg::Hello { .. } | Msg::Proof { .. } => {}
                },
            },
            Some(o) = out.recv() => match o {
                Out::All(text) => {
                    for (tx, _) in peers.values() {
                        let _ = tx.send(text.clone());
                    }
                }
                Out::Sweep => {
                    if swept_at.elapsed() >= Duration::from_secs(20) {
                        swept_at = Instant::now();
                        sweep(swept_tx.clone());
                    }
                }
                Out::To(id, text) => {
                    if let Some((tx, _)) = peers.get(&id) {
                        let _ = tx.send(text);
                    }
                }
            },
        }
    };
    // Leaving: the others drop this device from their lists at once.
    found.leave().await;
    result
}

enum Stream {
    Accepted(TcpStream),
    /// The address, and the id it said on the network (it must be who answers).
    /// To an address, and the id it should answer with (not known when found by a sweep).
    Dial(SocketAddr, Option<String>),
}

/// One connection, from the handshake to its end.
async fn connection(stream: Stream, me: Arc<Me>, account: Account, news: mpsc::UnboundedSender<Conn>, serial: u64) {
    let expected = match &stream {
        Stream::Dial(_, id) => id.clone(),
        Stream::Accepted(_) => None,
    };
    match talk(stream, &me, &account, &news, serial).await {
        Ok(id) => {
            let _ = news.send(Conn::Down { id, serial });
        }
        Err(e) => {
            log::debug!("connect: a connection ended: {e:#}");
            if let Some(id) = expected {
                let _ = news.send(Conn::Down { id, serial });
            }
        }
    }
    let _ = news.send(Conn::Ended { serial });
}

/// Says who this is, checks who the other side is, then carries messages both ways.
/// The other side's id, once it ends.
async fn talk(stream: Stream, me: &Me, account: &Account, news: &mpsc::UnboundedSender<Conn>, serial: u64) -> Result<String> {
    let (ws, expected) = match stream {
        Stream::Accepted(tcp) => (tokio::time::timeout(HANDSHAKE, tokio_tungstenite::accept_async(tcp)).await??, None),
        Stream::Dial(addr, id) => {
            let tcp = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(addr)).await??;
            let (ws, _) = tokio::time::timeout(HANDSHAKE, tokio_tungstenite::client_async(format!("ws://{addr}/"), tcp)).await??;
            (ws, id)
        }
    };
    let (mut sink, mut source) = ws.split();
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let hello = Msg::Hello { id: me.id.clone(), name: me.name.clone(), kind: me.kind, nonce: nonce.clone() };
    sink.send(Message::text(serde_json::to_string(&hello)?)).await?;
    let read = async |source: &mut futures_util::stream::SplitStream<_>| -> Result<Msg> {
        loop {
            let m: Message = tokio::time::timeout(HANDSHAKE, source.next()).await?.context("closed")??;
            if let Message::Text(t) = m {
                return Ok(serde_json::from_str(t.as_str())?);
            }
        }
    };
    let Msg::Hello { id, name, kind, nonce: theirs } = read(&mut source).await? else { bail!("no hello") };
    if id == me.id || expected.as_ref().is_some_and(|e| *e != id) {
        bail!("not who it said");
    }
    sink.send(Message::text(serde_json::to_string(&Msg::Proof { proof: account.proof(&theirs, &me.id) })?)).await?;
    let Msg::Proof { proof } = read(&mut source).await? else { bail!("no proof") };
    if !account.checks(&proof, &nonce, &id) {
        bail!("{name} couldn't prove it's signed in to this account");
    }
    let name = clean_name(&name);
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    news.send(Conn::Up { id: id.clone(), name, kind, tx, serial }).ok();
    let mut ping = tokio::time::interval(Duration::from_secs(20));
    let mut heard = Instant::now();
    loop {
        tokio::select! {
            m = source.next() => {
                let Some(Ok(m)) = m else { break };
                heard = Instant::now();
                match m {
                    Message::Text(t) => match serde_json::from_str::<Msg>(t.as_str()) {
                        Ok(msg) => {
                            news.send(Conn::Msg { id: id.clone(), msg, at: Instant::now() }).ok();
                        }
                        Err(e) => log::debug!("connect: a message that doesn't read: {e}"),
                    },
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            // Nothing more to send once this device stops Connect: the connection goes too.
            text = rx.recv() => {
                let Some(text) = text else { break };
                if sink.send(Message::text(text)).await.is_err() {
                    break;
                }
            }
            _ = ping.tick() => {
                if heard.elapsed() > SILENT || sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
        }
    }
    Ok(id)
}

/// A device's name as it gave it, for a list: no control characters, 40 characters at most.
fn clean_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    match name.trim() {
        "" => "Device".to_owned(),
        n => n.to_owned(),
    }
}

/// The same checks as a Jam's songs (see `jam::peer_track`): only YouTube ids and
/// pictures, though only your own devices get this far.
fn checked_state(mut s: State) -> State {
    s.track = s.track.and_then(crate::jam::peer_track);
    s.on = s.on.filter(|id| id.len() <= 64);
    s.volume = s.volume.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0));
    s
}

fn checked_queue(mut q: PlayQueue) -> Option<PlayQueue> {
    q.tracks.truncate(MAX_QUEUE);
    q.tracks = q.tracks.into_iter().map(crate::jam::peer_track).collect::<Option<_>>()?;
    if let Some(order) = &mut q.order {
        order.truncate(MAX_QUEUE);
        order.retain(|id| id.len() <= 64);
    }
    (q.index < q.tracks.len()).then_some(q)
}

fn checked_handoff(mut h: Handoff) -> Option<Handoff> {
    h.queue = h.queue.into_iter().map(crate::jam::peer_track).collect::<Option<_>>()?;
    (h.index < h.queue.len()).then_some(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_account_proves_itself() {
        let mine = Account::new("abc123||");
        let other = Account::new("xyz789||");
        assert_eq!(mine.tag, Account::new("abc123||").tag);
        assert_ne!(mine.tag, other.tag);
        assert_eq!(mine.tag.len(), 20);
        let proof = mine.proof("nonce1", "phone");
        assert!(mine.checks(&proof, "nonce1", "phone"));
        // Another account, another nonce, or another device's id: no.
        assert!(!other.checks(&proof, "nonce1", "phone"));
        assert!(!mine.checks(&proof, "nonce2", "phone"));
        assert!(!mine.checks(&proof, "nonce1", "pc"));
        assert!(!mine.checks("zz", "nonce1", "phone"));
    }

    #[test]
    fn messages_read_back() {
        let m = serde_json::to_string(&Msg::Cmd { cmd: Cmd::Seek { pos: 1500 } }).unwrap();
        assert_eq!(m, r#"{"t":"cmd","cmd":{"k":"seek","pos":1500}}"#);
        assert!(matches!(serde_json::from_str::<Msg>(r#"{"t":"take"}"#).unwrap(), Msg::Take));
        let s = serde_json::to_string(&Msg::State(Box::new(State { track: None, playing: true, pos: 42, ..State::default() }))).unwrap();
        assert!(matches!(serde_json::from_str::<Msg>(&s).unwrap(), Msg::State(s) if s.playing && s.pos == 42));
        // A remote says which device it's one for; a device playing says nothing of it.
        assert!(!s.contains("\"on\""));
        let s = serde_json::to_string(&Msg::State(Box::new(State { on: Some("b".into()), ..State::default() }))).unwrap();
        assert!(matches!(serde_json::from_str::<Msg>(&s).unwrap(), Msg::State(s) if s.on.as_deref() == Some("b")));
        assert_eq!(serde_json::to_string(&Cmd::Pause).unwrap(), r#"{"k":"pause"}"#);
        assert_eq!(serde_json::to_string(&Cmd::Repeat { mode: Loop::One }).unwrap(), r#"{"k":"repeat","mode":"one"}"#);
        // A queue with a song that isn't a YouTube video in it isn't taken.
        let bad = PlayQueue { tracks: vec![Track { id: "x".into(), ..Default::default() }], index: 0, order: None };
        assert!(checked_queue(bad).is_none());
        // Nor an index past its songs, nor a volume that's no number.
        let ok = Track { id: "aaaaaaaaaaa".into(), ..Default::default() };
        assert!(checked_queue(PlayQueue { tracks: vec![ok], index: 1, order: None }).is_none());
        assert_eq!(checked_state(State { volume: Some(f32::NAN), ..State::default() }).volume, None);
        // Playback moved (not a song picked on a remote) when it doesn't say.
        let h: Handoff = serde_json::from_str(r#"{"queue":[],"index":0,"pos":5,"playing":true}"#).unwrap();
        assert!(!h.picked);
        assert_eq!(clean_name("  Jason's\u{7} S23  "), "Jason's S23");
        assert_eq!(clean_name("\n"), "Device");
    }

    /// Two copies on this computer, signed in to the same (made-up) account, find each
    /// other over mDNS, prove themselves, and pass messages; a third, signed in to
    /// another, is never let in (`cargo test -- --ignored connect_live --nocapture`).
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn connect_live() {
        let start = |name: &str, account: &str| {
            let (out_tx, out_rx) = mpsc::unbounded_channel();
            let (ev_tx, ev_rx) = unbounded();
            let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
            let me = Me { id: uuid::Uuid::new_v4().simple().to_string(), name: name.to_owned(), kind: Kind::Computer };
            let events = Events { tx: ev_tx, wake: Arc::new(|| {}) };
            let account = Account::new(account);
            tokio::spawn(async move {
                if let Err(e) = serve(account, me, out_rx, stop_rx, &events).await {
                    println!("serve: {e:#}");
                }
            });
            Connect { out: out_tx, events: ev_rx, stop: Some(stop_tx) }
        };
        let a = start("A", "test-account||");
        let b = start("B", "test-account||");
        let c = start("C", "someone-else||");
        let wait = async |conn: &Connect, what: &str, matches: &dyn Fn(&Event) -> bool| -> Event {
            let until = Instant::now() + Duration::from_secs(20);
            loop {
                while let Some(e) = conn.try_recv() {
                    println!("{what}: {e:?}");
                    if matches(&e) {
                        return e;
                    }
                }
                assert!(Instant::now() < until, "{what}: nothing in 20 s");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        let Event::Joined { id: b_id, name, .. } = wait(&a, "A", &|e| matches!(e, Event::Joined { .. })).await else { unreachable!() };
        assert_eq!(name, "B");
        let Event::Joined { id: a_id, .. } = wait(&b, "B", &|e| matches!(e, Event::Joined { .. })).await else { unreachable!() };
        a.send_state(None, &State { track: None, playing: true, pos: 1234, ..State::default() });
        b.command(&a_id, Cmd::Next);
        let Event::State { state, .. } = wait(&b, "B", &|e| matches!(e, Event::State { .. })).await else { unreachable!() };
        assert_eq!((state.playing, state.pos), (true, 1234));
        let Event::Cmd { cmd, .. } = wait(&a, "A", &|e| matches!(e, Event::Cmd { .. })).await else { unreachable!() };
        assert_eq!(cmd, Cmd::Next);
        // A's queue reaches B; B, its remote, changes it and A's volume.
        let song = |id: &str| Track { id: id.into(), ..Default::default() };
        a.send_queue(None, &PlayQueue { tracks: vec![song("aaaaaaaaaaa"), song("bbbbbbbbbbb")], index: 1, order: None });
        let Event::Queue { queue, .. } = wait(&b, "B", &|e| matches!(e, Event::Queue { .. })).await else { unreachable!() };
        assert_eq!((queue.tracks.len(), queue.index), (2, 1));
        b.edit(&a_id, &PlayQueue { tracks: vec![song("bbbbbbbbbbb"), song("ccccccccccc")], index: 0, order: None });
        let Event::Edit { queue, .. } = wait(&a, "A", &|e| matches!(e, Event::Edit { .. })).await else { unreachable!() };
        assert_eq!(queue.tracks[1].id, "ccccccccccc");
        b.command(&a_id, Cmd::Volume { v: 0.25 });
        let Event::Cmd { cmd, .. } = wait(&a, "A", &|e| matches!(e, Event::Cmd { .. })).await else { unreachable!() };
        assert_eq!(cmd, Cmd::Volume { v: 0.25 });
        // C saw them all along, but none of them is its account's.
        assert!(std::iter::from_fn(|| c.try_recv()).all(|e| !matches!(e, Event::Joined { .. })));
        drop(b);
        let Event::Left { id } = wait(&a, "A", &|e| matches!(e, Event::Left { .. })).await else { unreachable!() };
        assert_eq!(id, b_id);
    }

    #[test]
    fn a_handoff_lands_in_its_queue() {
        let h = |index| Handoff { queue: Vec::new(), index, pos: 0, playing: true, picked: false };
        assert!(checked_handoff(h(0)).is_none());
    }
}
