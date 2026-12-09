//! Android's own mDNS (NsdManager, through android/java/.../Nsd.java) for `crate::lan`.
//!
//! Each browse or announcement gets an id picked here. One thread waits on Java for what's
//! found (blocked in `ytmNsdNext`, not polling) and hands it to the browse it's for.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{LazyLock, Mutex, Once};

use jni::objects::{JObject, JString, JValue};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::lan::{Found, Seen, escape_instance};

struct Route {
    tx: UnboundedSender<Seen>,
    /// "_googlecast._tcp.local."
    service: String,
}

static ROUTES: LazyLock<Mutex<HashMap<i32, Route>>> = LazyLock::new(Default::default);
static NEXT_ID: AtomicI32 = AtomicI32::new(1);
static PUMP: Once = Once::new();

fn routes() -> std::sync::MutexGuard<'static, HashMap<i32, Route>> {
    ROUTES.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// "_googlecast._tcp.local." as NsdManager wants it: "_googlecast._tcp".
fn nsd_type(service: &str) -> &str {
    service.trim_end_matches('.').trim_end_matches(".local")
}

pub fn browse(service: &str) -> anyhow::Result<(i32, UnboundedReceiver<Seen>)> {
    pump();
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = unbounded_channel();
    routes().insert(id, Route { tx, service: service.to_owned() });
    let started = super::with_java(|env, activity| {
        let ty = env.new_string(nsd_type(service))?;
        env.call_method(activity, "ytmNsdBrowse", "(ILjava/lang/String;)V", &[JValue::Int(id), JValue::Object(&ty)])?;
        Ok(())
    });
    if let Err(e) = started {
        routes().remove(&id);
        return Err(e.context("couldn't look on the network"));
    }
    Ok((id, rx))
}

/// The service a browse looks for.
pub fn service_of(id: i32) -> Option<String> {
    routes().get(&id).map(|r| r.service.clone())
}

/// Announces `instance` of `service` on `port`, until `stop`ped.
pub fn register(service: &str, instance: &str, port: u16, txt: &[(&str, &str)]) -> anyhow::Result<i32> {
    pump();
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    super::with_java(|env, activity| {
        let ty = env.new_string(nsd_type(service))?;
        let name = env.new_string(instance)?;
        let kv = env.new_object_array((txt.len() * 2) as i32, "java/lang/String", JObject::null())?;
        for (i, (k, v)) in txt.iter().enumerate() {
            let k = env.new_string(k)?;
            let v = env.new_string(v)?;
            env.set_object_array_element(&kv, (i * 2) as i32, k)?;
            env.set_object_array_element(&kv, (i * 2 + 1) as i32, v)?;
        }
        env.call_method(
            activity,
            "ytmNsdRegister",
            "(ILjava/lang/String;Ljava/lang/String;I[Ljava/lang/String;)V",
            &[JValue::Int(id), JValue::Object(&ty), JValue::Object(&name), JValue::Int(i32::from(port)), JValue::Object(&kv)],
        )?;
        Ok(())
    })
    .map_err(|e| e.context("couldn't say so on the network"))?;
    Ok(id)
}

/// Stops a browse (its receiver then ends) or an announcement.
pub fn stop(id: i32) {
    routes().remove(&id);
    let _ = super::with_java(|env, activity| {
        env.call_method(activity, "ytmNsdStop", "(I)V", &[JValue::Int(id)])?;
        Ok(())
    });
}

/// Starts the thread that takes what Java found, once.
fn pump() {
    PUMP.call_once(|| {
        let spawned = std::thread::Builder::new().name("nsd".into()).spawn(|| {
            loop {
                let next = super::with_java(|env, activity| {
                    let v = env.call_method(activity, "ytmNsdNext", "()Ljava/lang/String;", &[])?.l()?;
                    if v.is_null() {
                        return Ok(None);
                    }
                    let s: String = env.get_string(&JString::from(v))?.into();
                    Ok(Some(s))
                });
                match next {
                    Ok(Some(line)) => dispatch(&line),
                    Ok(None) => {}
                    Err(e) => {
                        log::warn!("nsd: {e:#}");
                        std::thread::sleep(std::time::Duration::from_secs(5));
                    }
                }
            }
        });
        if let Err(e) = spawned {
            log::warn!("nsd: couldn't start: {e}");
        }
    });
}

/// What Java sent (see Nsd.java), turned into a `Seen` for its browse.
fn dispatch(line: &str) {
    let mut f = line.split('\u{1e}');
    let (Some(kind), Some(id), Some(name)) = (f.next(), f.next().and_then(|i| i.parse::<i32>().ok()), f.next()) else { return };
    let addrs = f.next().unwrap_or("");
    let port = f.next().and_then(|p| p.parse::<u16>().ok()).unwrap_or(0);
    let txt = f.next().unwrap_or("");
    let routes = routes();
    let route = routes.get(&id);
    if kind == "E" {
        log::warn!("nsd: {}: {name}", route.map_or("announcing", |r| r.service.as_str()));
        return;
    }
    let Some(route) = route else { return };
    let fullname = format!("{}.{}", escape_instance(name), route.service);
    let seen = match kind {
        "R" => Seen::Resolved(Found {
            fullname,
            addrs: addrs.split('\u{1f}').filter_map(|a| a.parse::<Ipv4Addr>().ok()).collect(),
            port,
            txt: txt
                .split('\u{1f}')
                .filter_map(|kv| kv.split_once('\u{1d}'))
                .map(|(k, v)| (k.to_ascii_lowercase(), v.to_owned()))
                .collect(),
        }),
        "L" => Seen::Removed(fullname),
        _ => return,
    };
    let _ = route.tx.send(seen);
}
