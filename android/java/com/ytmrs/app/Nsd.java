package com.ytmrs.app;

import android.content.Context;
import android.net.nsd.NsdManager;
import android.net.nsd.NsdServiceInfo;
import android.os.Build;

import java.net.Inet4Address;
import java.net.InetAddress;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.Executor;
import java.util.concurrent.LinkedBlockingQueue;

/**
 * Finding services on the Wi-Fi (Your devices, Chromecast, AirPlay) and announcing this
 * device, through Android's own mDNS (NsdManager). On Android 17 an app's own multicast
 * socket hears only itself; the system's discovery hears the network.
 *
 * Rust (src/android/nsd.rs) names each browse or announcement with an id it picks, and
 * takes what's found from {@link #next()}, which waits: one line per event, fields split
 * by \u001e: kind (R resolved, L lost, E error), id, service name, IPv4 addresses (split
 * by \u001f), port, TXT entries (key \u001d value, split by \u001f).
 */
final class Nsd {
    private Nsd() {}

    private static final String FS = "\u001e";
    private static final String LS = "\u001f";
    private static final String KV = "\u001d";
    private static final Executor DIRECT = new Executor() {
        public void execute(Runnable r) {
            r.run();
        }
    };

    private static final LinkedBlockingQueue<String> EVENTS = new LinkedBlockingQueue<>();
    private static final Map<Integer, Browse> BROWSES = new HashMap<>();
    private static final Map<Integer, NsdManager.RegistrationListener> ADVERTS = new HashMap<>();

    /** Before Android 14 NsdManager resolves one service at a time: the rest wait here. */
    private static final ArrayDeque<Object[]> RESOLVES = new ArrayDeque<>();
    private static boolean resolving;

    private static NsdManager manager(Context c) {
        return (NsdManager) c.getApplicationContext().getSystemService(Context.NSD_SERVICE);
    }

    static String next() throws InterruptedException {
        return EVENTS.take();
    }

    private static void emit(String kind, int id, String name, List<String> addrs, int port, Map<String, byte[]> txt) {
        StringBuilder a = new StringBuilder();
        if (addrs != null) {
            for (String s : addrs) {
                if (a.length() > 0) a.append(LS);
                a.append(s);
            }
        }
        StringBuilder t = new StringBuilder();
        if (txt != null) {
            for (Map.Entry<String, byte[]> e : txt.entrySet()) {
                if (t.length() > 0) t.append(LS);
                t.append(e.getKey()).append(KV);
                if (e.getValue() != null) t.append(new String(e.getValue(), StandardCharsets.UTF_8));
            }
        }
        EVENTS.offer(kind + FS + id + FS + (name == null ? "" : name) + FS + a + FS + port + FS + t);
    }

    private static void error(int id, String what) {
        emit("E", id, what, null, 0, null);
    }

    private static List<String> v4(List<InetAddress> all) {
        List<String> out = new ArrayList<>();
        if (all != null) {
            for (InetAddress ip : all) {
                if (ip instanceof Inet4Address) out.add(ip.getHostAddress());
            }
        }
        return out;
    }

    /** One browse: its listener, and the services it's following (Android 14 and later). */
    private static final class Browse {
        final int id;
        NsdManager.DiscoveryListener listener;
        final Map<String, Object> following = new HashMap<>();
        boolean stopped;

        Browse(int id) {
            this.id = id;
        }
    }

    static synchronized void browse(Context c, final int id, String type) {
        final NsdManager nsd = manager(c);
        if (nsd == null) {
            error(id, "no NsdManager");
            return;
        }
        final Browse b = new Browse(id);
        b.listener = new NsdManager.DiscoveryListener() {
            public void onDiscoveryStarted(String t) {}

            public void onDiscoveryStopped(String t) {}

            public void onStartDiscoveryFailed(String t, int code) {
                error(id, "couldn't start looking (" + code + ")");
            }

            public void onStopDiscoveryFailed(String t, int code) {}

            public void onServiceFound(NsdServiceInfo info) {
                found(nsd, b, info);
            }

            public void onServiceLost(NsdServiceInfo info) {
                lost(nsd, b, info.getServiceName());
            }
        };
        BROWSES.put(id, b);
        try {
            nsd.discoverServices(type, NsdManager.PROTOCOL_DNS_SD, b.listener);
        } catch (Exception e) {
            BROWSES.remove(id);
            error(id, "couldn't start looking: " + e);
        }
    }

    private static synchronized void found(final NsdManager nsd, final Browse b, NsdServiceInfo info) {
        final String name = info.getServiceName();
        if (b.stopped || b.following.containsKey(name)) {
            return;
        }
        if (Build.VERSION.SDK_INT >= 34) {
            Object cb = Follow.start(nsd, b, info);
            if (cb != null) b.following.put(name, cb);
        } else {
            b.following.put(name, Boolean.TRUE);
            RESOLVES.add(new Object[] {nsd, b, info});
            resolveNext();
        }
    }

    private static synchronized void lost(NsdManager nsd, Browse b, String name) {
        Object cb = b.following.remove(name);
        if (cb != null && Build.VERSION.SDK_INT >= 34) {
            Follow.stop(nsd, cb);
        }
        if (!b.stopped) emit("L", b.id, name, null, 0, null);
    }

    /** Android 13 and older: resolves one service, then the next waiting. */
    private static synchronized void resolveNext() {
        if (resolving) return;
        final Object[] job = RESOLVES.poll();
        if (job == null) return;
        final NsdManager nsd = (NsdManager) job[0];
        final Browse b = (Browse) job[1];
        final NsdServiceInfo info = (NsdServiceInfo) job[2];
        if (b.stopped) {
            resolveNext();
            return;
        }
        resolving = true;
        try {
            nsd.resolveService(info, new NsdManager.ResolveListener() {
                public void onResolveFailed(NsdServiceInfo i, int code) {
                    synchronized (Nsd.class) {
                        resolving = false;
                        // Found again later is resolved again.
                        b.following.remove(i.getServiceName());
                        resolveNext();
                    }
                }

                public void onServiceResolved(NsdServiceInfo i) {
                    synchronized (Nsd.class) {
                        resolving = false;
                        if (!b.stopped && i.getHost() != null) {
                            List<InetAddress> one = new ArrayList<>();
                            one.add(i.getHost());
                            emit("R", b.id, i.getServiceName(), v4(one), i.getPort(), i.getAttributes());
                        }
                        resolveNext();
                    }
                }
            });
        } catch (Exception e) {
            resolving = false;
            b.following.remove(info.getServiceName());
            resolveNext();
        }
    }

    /** Android 14 and later: follows a service, told again when its address or TXT changes. */
    private static final class Follow {
        static Object start(NsdManager nsd, final Browse b, NsdServiceInfo info) {
            NsdManager.ServiceInfoCallback cb = new NsdManager.ServiceInfoCallback() {
                public void onServiceInfoCallbackRegistrationFailed(int code) {
                    synchronized (Nsd.class) {
                        b.following.remove(info.getServiceName());
                    }
                }

                public void onServiceUpdated(NsdServiceInfo i) {
                    synchronized (Nsd.class) {
                        if (!b.stopped) emit("R", b.id, i.getServiceName(), v4(i.getHostAddresses()), i.getPort(), i.getAttributes());
                    }
                }

                public void onServiceLost() {
                    synchronized (Nsd.class) {
                        if (!b.stopped) emit("L", b.id, info.getServiceName(), null, 0, null);
                    }
                }

                public void onServiceInfoCallbackUnregistered() {}
            };
            try {
                nsd.registerServiceInfoCallback(info, DIRECT, cb);
                return cb;
            } catch (Exception e) {
                return null;
            }
        }

        static void stop(NsdManager nsd, Object cb) {
            try {
                nsd.unregisterServiceInfoCallback((NsdManager.ServiceInfoCallback) cb);
            } catch (Exception e) {
                // Already gone.
            }
        }
    }

    static synchronized void register(Context c, final int id, String type, String name, int port, String[] kv) {
        NsdManager nsd = manager(c);
        if (nsd == null) {
            error(id, "no NsdManager");
            return;
        }
        NsdServiceInfo info = new NsdServiceInfo();
        info.setServiceName(name);
        info.setServiceType(type);
        info.setPort(port);
        for (int i = 0; i + 1 < kv.length; i += 2) {
            info.setAttribute(kv[i], kv[i + 1]);
        }
        NsdManager.RegistrationListener l = new NsdManager.RegistrationListener() {
            public void onRegistrationFailed(NsdServiceInfo i, int code) {
                error(id, "couldn't announce (" + code + ")");
            }

            public void onUnregistrationFailed(NsdServiceInfo i, int code) {}

            public void onServiceRegistered(NsdServiceInfo i) {}

            public void onServiceUnregistered(NsdServiceInfo i) {}
        };
        ADVERTS.put(id, l);
        try {
            nsd.registerService(info, NsdManager.PROTOCOL_DNS_SD, l);
        } catch (Exception e) {
            ADVERTS.remove(id);
            error(id, "couldn't announce: " + e);
        }
    }

    /** Stops a browse or an announcement. */
    static synchronized void stop(Context c, int id) {
        NsdManager nsd = manager(c);
        Browse b = BROWSES.remove(id);
        if (b != null) {
            b.stopped = true;
            if (nsd != null) {
                try {
                    nsd.stopServiceDiscovery(b.listener);
                } catch (Exception e) {
                    // Never started.
                }
                if (Build.VERSION.SDK_INT >= 34) {
                    for (Object cb : b.following.values()) Follow.stop(nsd, cb);
                }
            }
            b.following.clear();
        }
        NsdManager.RegistrationListener l = ADVERTS.remove(id);
        if (l != null && nsd != null) {
            try {
                nsd.unregisterService(l);
            } catch (Exception e) {
                // Never registered.
            }
        }
    }
}
