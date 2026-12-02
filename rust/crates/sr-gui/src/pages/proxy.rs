//! Proxy: the local proxy apps can be pointed at, and phone proxies that share a phone's
//! mobile data as one more connection.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText, Ui};
use sr_api::LinkSnapshot;
use sr_config::{ProxyConfig, ProxyKind};
use sr_core::family::Family;
use sr_core::scheduler::LinkState;
use sr_linux::identity::SavedNetwork;

use super::title;
use crate::icons;
use crate::jobs::{self, Job};
use crate::model::Model;
use crate::theme;
use crate::widgets::{
    card, danger_button, muted, primary_button, secondary_button, section, segmented, setting_row,
};

#[derive(Default)]
pub struct State {
    listen: Option<String>,
    error: Option<String>,
    /// Saved networks, read on a background thread when the dialog first opens.
    saved: Arc<Mutex<Option<Vec<SavedNetwork>>>>,
    saved_started: bool,
    form: Option<Form>,
}

/// The add or edit dialog for one phone proxy.
#[derive(Default)]
struct Form {
    /// The name it had, when editing.
    original: Option<String>,
    name: String,
    kind: ProxyKind,
    port: String,
    networks: Vec<String>,
    fixed: String,
    user: String,
    pass: String,
    error: Option<String>,
}

pub fn show(ui: &mut Ui, m: &mut Model, st: &mut State) {
    title(
        ui,
        "Proxy",
        "The local proxy your browser and apps can use, and phone proxies that share a phone's mobile data.",
    );
    local(ui, m, st);
    phones(ui, m, st);
    dialog(ui, m, st);
}

fn local(ui: &mut Ui, m: &mut Model, st: &mut State) {
    let default = m.store.config.proxy_listen.clone();
    let listen = st.listen.get_or_insert(default);
    let running = m.backend.proxy_listen().map(str::to_owned);
    section(
        ui,
        "Local proxy",
        Some("SOCKS5 and HTTP on this computer. Apps you point at it spread their connections over every link, with no admin rights, on Linux, macOS and Windows."),
        |ui| {
            ui.horizontal(|ui| {
                let (icon, color, text) = match &running {
                    Some(addr) => (icons::CHECK_CIRCLE, theme::good(), format!("Running on {addr}")),
                    None => (icons::STOP, theme::muted(), "Stopped".to_owned()),
                };
                ui.label(RichText::new(icon).size(16.0).color(color));
                ui.label(RichText::new(text).color(color).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if running.is_some() {
                        if ui.add(secondary_button(&format!("{}  Stop", icons::STOP))).clicked() {
                            m.backend.stop_proxy();
                            st.error = None;
                        }
                    } else if ui
                        .add(primary_button(&format!("{}  Start", icons::PLAY)))
                        .clicked()
                    {
                        st.error = m.backend.start_proxy(listen).err();
                        if st.error.is_none() && *listen != m.store.config.proxy_listen {
                            m.store.config.proxy_listen = listen.clone();
                            m.store.save();
                        }
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label("Address");
                ui.add_enabled(
                    running.is_none(),
                    egui::TextEdit::singleline(listen).desired_width(200.0),
                );
                if running.is_some() {
                    muted(ui, "Stop the proxy to change it.");
                }
            });
            if let Some(e) = &st.error {
                ui.colored_label(theme::bad(), format!("{}  {e}", icons::X_CIRCLE));
            }
            let mut auto = m.store.config.proxy_autostart;
            if setting_row(
                ui,
                &mut auto,
                "Start with Smart Routing",
                "The proxy is ready whenever the background service or this window runs.",
            ) {
                m.store.config.proxy_autostart = auto;
                m.store.save();
            }
            let addr = running.unwrap_or_else(|| listen.clone());
            egui::CollapsingHeader::new("How to use it")
                .id_salt("proxy-howto")
                .show(ui, |ui| howto(ui, &addr));
        },
    );
}

fn howto(ui: &mut Ui, addr: &str) {
    muted(
        ui,
        "In a browser, choose a SOCKS5 proxy with this address and turn on \"Proxy DNS\". In a terminal, use the lines below.",
    );
    let rows = [
        ("SOCKS5", addr.to_owned()),
        ("HTTP and HTTPS", format!("http://{addr}")),
        ("Terminal", format!("export ALL_PROXY=socks5h://{addr}")),
        (
            "curl",
            format!("curl --proxy socks5h://{addr} https://example.com"),
        ),
        ("Live numbers", format!("http://{addr}/stats")),
    ];
    egui::Grid::new("proxy-howto-grid")
        .num_columns(3)
        .spacing([14.0, 8.0])
        .show(ui, |ui| {
            for (label, text) in rows {
                ui.label(RichText::new(label).color(theme::muted()));
                ui.add(egui::Label::new(RichText::new(&text).monospace()).truncate());
                if ui.small_button(icons::COPY).on_hover_text("Copy").clicked() {
                    ui.ctx().copy_text(text);
                }
                ui.end_row();
            }
        });
}

/// A trusted network in words: a USB phone by its name, a saved network by its own name.
fn network_label(m: &Model, key: &str) -> String {
    m.snapshot
        .as_ref()
        .and_then(|s| {
            s.stats
                .iter()
                .find(|l| l.network.as_deref() == Some(key))
                .map(|l| {
                    l.display_name
                        .clone()
                        .or_else(|| l.product.clone())
                        .unwrap_or_else(|| l.name.clone())
                })
        })
        .unwrap_or_else(|| {
            if key.starts_with("usb:") {
                "a phone on USB".to_owned()
            } else {
                key.to_owned()
            }
        })
}

fn networks_label(m: &Model, keys: &[String]) -> String {
    keys.iter()
        .map(|k| network_label(m, k))
        .collect::<Vec<_>>()
        .join(" or ")
}

/// What a phone proxy is doing now, in words, with a tone.
fn phone_status(m: &Model, p: &ProxyConfig) -> (String, egui::Color32, &'static str) {
    let snap = m.snapshot.as_ref();
    let slot: Option<&LinkSnapshot> =
        snap.and_then(|s| s.stats.iter().find(|l| l.name == p.name && l.present));
    let note = snap.and_then(|s| {
        s.plan
            .warnings
            .iter()
            .find(|w| w.contains(&p.name))
            .cloned()
    });
    match slot {
        Some(l) if l.state[Family::V4.idx()] == LinkState::Up => {
            let _ = l;
            let via = networks_label(m, &p.networks);
            (
                if via.is_empty() {
                    "Online".into()
                } else {
                    format!("Online, through {via}")
                },
                theme::good(),
                icons::CHECK_CIRCLE,
            )
        }
        Some(_) => (
            "Not answering. It rests and is tried again.".into(),
            theme::bad(),
            icons::X_CIRCLE,
        ),
        None => (
            note.unwrap_or_else(|| {
                if p.networks.is_empty() {
                    "Waiting for its address to answer.".into()
                } else {
                    format!("Waiting for {}", networks_label(m, &p.networks))
                }
            }),
            theme::warn(),
            icons::WARNING,
        ),
    }
}

fn phones(ui: &mut Ui, m: &mut Model, st: &mut State) {
    section(
        ui,
        "Phone proxies",
        Some("A proxy app on your phone (SOCKS5 or HTTP) shares its mobile data. Smart Routing finds it on the networks you trust and uses it as one more connection."),
        |ui| {
            if m.store.config.proxies.is_empty() {
                muted(ui, "No phone proxy yet.");
            }
            let list = m.store.config.proxies.clone();
            let mut remove = None;
            for (i, p) in list.iter().enumerate() {
                let (status, color, icon) = phone_status(m, p);
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(icons::BROADCAST)
                                .size(20.0)
                                .color(theme::swatch("amber")),
                        );
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(
                                RichText::new(&p.name)
                                    .font(egui::FontId::new(15.0, theme::semibold())),
                            );
                            let place = p.addr.map_or_else(
                                || format!("port {} on {}", p.port, networks_label(m, &p.networks)),
                                |a| a.to_string(),
                            );
                            ui.label(
                                RichText::new(format!("{} · {place}", p.kind.label()))
                                    .small()
                                    .color(theme::muted()),
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(icon).color(color));
                                ui.label(RichText::new(status).color(color));
                            });
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            if ui.add(danger_button("Remove")).clicked() {
                                remove = Some(i);
                            }
                            if ui.add(secondary_button("Edit")).clicked() {
                                st.form = Some(Form {
                                    original: Some(p.name.clone()),
                                    name: p.name.clone(),
                                    kind: p.kind,
                                    port: p.port.to_string(),
                                    networks: p.networks.clone(),
                                    fixed: p.addr.map(|a| a.to_string()).unwrap_or_default(),
                                    user: p.user.clone().unwrap_or_default(),
                                    pass: String::new(),
                                    error: None,
                                });
                            }
                        });
                    });
                });
            }
            if let Some(i) = remove {
                m.store.config.proxies.remove(i);
                m.store.save();
            }
            ui.add_space(4.0);
            if ui
                .add(primary_button(&format!("{}  Add a phone proxy", icons::PLUS)))
                .clicked()
            {
                st.form = Some(Form {
                    port: sr_config::DEFAULT_PROXY_PORT.to_string(),
                    ..Form::default()
                });
            }
        },
    );
}

/// Networks a phone proxy can sit on: saved Wi-Fi and wired profiles, and phones on USB.
fn networks(m: &Model, st: &mut State) -> Option<Vec<(String, String, bool)>> {
    if !st.saved_started {
        st.saved_started = true;
        if m.is_demo() {
            *st.saved.lock().unwrap_or_else(|e| e.into_inner()) = Some(demo_networks());
        } else {
            let slot = Arc::clone(&st.saved);
            let ctx = m.ctx.clone();
            std::thread::spawn(move || {
                let found = sr_linux::identity::saved_networks();
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(found);
                ctx.request_repaint();
            });
        }
    }
    let saved = st.saved.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    // (key, label, connected now)
    let mut out: Vec<(String, String, bool)> = Vec::new();
    if let Some(snap) = &m.snapshot {
        for l in snap.stats.iter().filter(|l| l.present && l.phone) {
            if let Some(key) = &l.network {
                let label = l
                    .display_name
                    .clone()
                    .or_else(|| l.product.clone())
                    .unwrap_or_else(|| l.name.clone());
                out.push((key.clone(), format!("{label} (USB)"), true));
            }
        }
    }
    for n in saved {
        if !out.iter().any(|(k, _, _)| *k == n.name) {
            let kind = if n.kind.contains("wireless") || n.kind == "wifi" {
                "Wi-Fi"
            } else {
                "Cable"
            };
            out.push((n.name.clone(), format!("{} ({kind})", n.name), n.active));
        }
    }
    out.sort_by_key(|(_, label, active)| (!active, label.to_lowercase()));
    Some(out)
}

fn dialog(ui: &mut Ui, m: &mut Model, st: &mut State) {
    if st.form.is_none() {
        return;
    }
    let choices = networks(m, st);
    let Some(mut form) = st.form.take() else {
        return;
    };
    let (mut save, mut close) = (false, false);
    let modal = egui::Modal::new(egui::Id::unique("phone-proxy")).show(ui.ctx(), |ui| {
        ui.set_width(500.0);
        ui.label(
            RichText::new(if form.original.is_some() {
                "Edit phone proxy"
            } else {
                "Add a phone proxy"
            })
            .font(egui::FontId::new(18.0, theme::semibold())),
        );
        muted(
            ui,
            "Turn on the proxy app on the phone and connect the phone by USB tethering or its hotspot.",
        );
        ui.add_space(8.0);
        scan(ui, m, &mut form);
        ui.add_space(6.0);
        ui.label(RichText::new("Where is the phone?").strong());
        muted(
            ui,
            "Tick the networks the phone shares. The proxy is found at that network's gateway each time you join it. Only tick networks you control: the proxy receives traffic from your apps.",
        );
        match &choices {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    muted(ui, "Reading your saved networks…");
                });
            }
            Some(list) if list.is_empty() => {
                muted(ui, "No saved networks found. Connect the phone, then scan above.");
            }
            Some(list) => {
                egui::ScrollArea::vertical()
                    .max_height(150.0)
                    .show(ui, |ui| {
                        for (key, label, active) in list {
                            let mut ticked = form.networks.contains(key);
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut ticked, label.as_str()).changed() {
                                    if ticked {
                                        form.networks.push(key.clone());
                                    } else {
                                        form.networks.retain(|n| n != key);
                                    }
                                }
                                if *active {
                                    ui.label(
                                        RichText::new("connected").small().color(theme::good()),
                                    );
                                }
                            });
                        }
                    });
            }
        }
        ui.add_space(6.0);
        egui::Grid::new("phone-proxy-grid")
            .num_columns(2)
            .spacing([16.0, 10.0])
            .show(ui, |ui| {
                ui.label("Name");
                ui.add(
                    egui::TextEdit::singleline(&mut form.name)
                        .hint_text("Pixel 8")
                        .char_limit(40)
                        .desired_width(220.0),
                );
                ui.end_row();
                ui.label("Type");
                segmented(
                    ui,
                    &mut form.kind,
                    &[(ProxyKind::Socks5, "SOCKS5"), (ProxyKind::Http, "HTTP")],
                );
                ui.end_row();
                ui.label("Port");
                ui.add(
                    egui::TextEdit::singleline(&mut form.port)
                        .hint_text("1080")
                        .desired_width(90.0),
                );
                ui.end_row();
            });
        egui::CollapsingHeader::new("The proxy needs a login")
            .id_salt("phone-login")
            .default_open(!form.user.is_empty())
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut form.user)
                            .hint_text("user name")
                            .desired_width(150.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut form.pass)
                            .password(true)
                            .hint_text(if form.original.is_some() {
                                "unchanged"
                            } else {
                                "password"
                            })
                            .desired_width(150.0),
                    );
                });
            });
        egui::CollapsingHeader::new("Use a fixed address instead")
            .id_salt("phone-fixed")
            .default_open(!form.fixed.is_empty())
            .show(ui, |ui| {
                muted(ui, "Only for a proxy whose address never changes, such as another computer.");
                ui.add(
                    egui::TextEdit::singleline(&mut form.fixed)
                        .hint_text("192.168.42.129:1080")
                        .desired_width(220.0),
                );
            });
        if let Some(e) = &form.error {
            ui.colored_label(theme::bad(), format!("{}  {e}", icons::X_CIRCLE));
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.add(primary_button("Save")).clicked() {
                save = true;
            }
            if ui.add(secondary_button("Cancel")).clicked() {
                close = true;
            }
        });
    });
    if save {
        match apply(m, &form) {
            Ok(()) => return,
            Err(e) => form.error = Some(e),
        }
    }
    if !close && !modal.should_close() {
        st.form = Some(form);
    }
}

/// "Find my phone": what answered on each connected network, with one click to use it.
fn scan(ui: &mut Ui, m: &mut Model, form: &mut Form) {
    let job = jobs::get(&m.phones);
    let busy = matches!(job, Job::Running(_));
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                !busy,
                secondary_button(&format!("{}  Find my phone", icons::MAGNIFYING_GLASS)),
            )
            .clicked()
        {
            jobs::start_scan(m.ctx.clone(), &m.phones);
        }
        if busy {
            ui.spinner();
            muted(ui, "Looking at each network's gateway…");
        }
    });
    if let Job::Done(found) = job {
        if found.is_empty() {
            muted(
                ui,
                "No proxy answered. Check that the proxy app is running, then try again.",
            );
        }
        for f in found {
            let network = f.network.clone().unwrap_or_else(|| f.link.clone());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(icons::CHECK_CIRCLE).color(theme::good()));
                ui.label(format!(
                    "A {} proxy answered on {network}, port {}.",
                    f.kind.label(),
                    f.addr.port()
                ));
                if ui.small_button("Use this").clicked() {
                    if !form.networks.contains(&network) {
                        form.networks.push(network.clone());
                    }
                    form.kind = f.kind;
                    form.port = f.addr.port().to_string();
                    if form.name.trim().is_empty() {
                        form.name = network.clone();
                    }
                }
            });
        }
    }
}

fn apply(m: &mut Model, form: &Form) -> Result<(), String> {
    let name = form.name.trim().to_owned();
    if name.is_empty() {
        return Err("Give the phone proxy a name.".into());
    }
    let taken = m
        .store
        .config
        .proxies
        .iter()
        .any(|p| p.name == name && form.original.as_deref() != Some(name.as_str()));
    if taken {
        return Err(format!("There is already a proxy called {name}."));
    }
    let fixed = form.fixed.trim();
    let addr = if fixed.is_empty() {
        None
    } else {
        Some(
            fixed
                .parse::<std::net::SocketAddr>()
                .map_err(|_| "A fixed address looks like 192.168.42.129:1080.".to_owned())?,
        )
    };
    if addr.is_none() && form.networks.is_empty() {
        return Err("Tick the network the phone shares, or give a fixed address.".into());
    }
    let port = match addr {
        Some(a) => a.port(),
        None => form
            .port
            .trim()
            .parse()
            .map_err(|_| "The port is a number such as 1080.".to_owned())?,
    };
    let previous = form
        .original
        .as_ref()
        .and_then(|o| m.store.config.proxies.iter().position(|p| p.name == *o));
    let some = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_owned());
    let pass = some(&form.pass).or_else(|| {
        // An empty password field while editing keeps the saved one.
        previous.and_then(|i| m.store.config.proxies[i].pass.clone())
    });
    let proxy = ProxyConfig {
        name,
        kind: form.kind,
        networks: if addr.is_some() {
            Vec::new()
        } else {
            form.networks.clone()
        },
        port,
        addr,
        user: some(&form.user),
        pass,
        via: None,
    };
    match previous {
        Some(i) => m.store.config.proxies[i] = proxy,
        None => m.store.config.proxies.push(proxy),
    }
    m.store.save();
    Ok(())
}

fn demo_networks() -> Vec<SavedNetwork> {
    [
        ("Home Wi-Fi", "802-11-wireless", "wlan0", true),
        ("Office cable", "802-3-ethernet", "eno1", false),
        ("Pixel 8 hotspot", "802-11-wireless", "", false),
        ("Cafe Wi-Fi", "802-11-wireless", "", false),
    ]
    .into_iter()
    .map(|(name, kind, device, active)| SavedNetwork {
        name: name.into(),
        kind: kind.into(),
        device: device.into(),
        active,
    })
    .collect()
}
