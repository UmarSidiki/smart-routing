//! Adding or editing a phone proxy. Adding starts by looking for one, so the usual case is one
//! click; the full form is there for a proxy that is not found or needs a login.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText, Ui};
use sr_config::{ProxyConfig, ProxyKind};
use sr_linux::identity::SavedNetwork;
use sr_proxy::discover::Found;

use super::network_label;
use crate::icons;
use crate::jobs::{self, Job};
use crate::model::Model;
use crate::theme;
use crate::widgets::{muted, primary_button, secondary_button, segmented};

/// The add or edit dialog for one phone proxy.
#[derive(Default)]
pub struct Form {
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
    /// The by-hand fields are shown (always when editing).
    by_hand: bool,
}

impl Form {
    pub fn new() -> Self {
        Self {
            port: sr_config::DEFAULT_PROXY_PORT.to_string(),
            ..Self::default()
        }
    }

    pub fn edit(p: &ProxyConfig) -> Self {
        Self {
            original: Some(p.name.clone()),
            name: p.name.clone(),
            kind: p.kind,
            port: p.port.to_string(),
            networks: p.networks.clone(),
            fixed: p.addr.map(|a| a.to_string()).unwrap_or_default(),
            user: p.user.clone().unwrap_or_default(),
            pass: String::new(),
            error: None,
            by_hand: true,
        }
    }
}

/// Saved networks, read on a background thread when the dialog first needs them.
#[derive(Default)]
pub struct Saved {
    list: Arc<Mutex<Option<Vec<SavedNetwork>>>>,
    started: bool,
}

/// Show the dialog while there is a form; it closes itself on save or cancel.
pub fn show(ui: &mut Ui, m: &mut Model, slot: &mut Option<Form>, saved: &mut Saved) {
    let Some(mut form) = slot.take() else {
        return;
    };
    let adding = form.original.is_none();
    let (mut save, mut close) = (false, false);
    let mut added = None;
    let modal = egui::Modal::new(egui::Id::unique("phone-proxy")).show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        ui.label(
            RichText::new(if adding {
                "Add a proxy".to_owned()
            } else {
                format!("Edit {}", form.original.as_deref().unwrap_or_default())
            })
            .font(egui::FontId::new(18.0, theme::semibold())),
        );
        if adding {
            muted(
                ui,
                "Start the proxy app on the phone (EasyProxy or similar; it also shares the phone's VPN), then connect the phone with USB tethering or join its hotspot. Proxies found on your connections are listed here. For a network's own proxy server, set it up by hand.",
            );
            ui.add_space(8.0);
            added = found_list(ui, m);
            ui.add_space(6.0);
        }
        let header = egui::CollapsingHeader::new(RichText::new("Set it up by hand").strong())
            .id_salt("phone-by-hand")
            .open(form.by_hand.then_some(true))
            .show(ui, |ui| by_hand(ui, m, &mut form, saved));
        if header.header_response.clicked() {
            form.by_hand = !form.by_hand;
        }
        if let Some(e) = &form.error {
            ui.colored_label(theme::bad(), format!("{}  {e}", icons::X_CIRCLE));
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if form.by_hand && ui.add(primary_button("Save")).clicked() {
                save = true;
            }
            if ui.add(secondary_button("Cancel")).clicked() {
                close = true;
            }
        });
    });
    if let Some(f) = added {
        match apply(m, &from_found(m, &f)) {
            Ok(()) => return,
            Err(e) => form.error = Some(e),
        }
    }
    if save {
        match apply(m, &form) {
            Ok(()) => return,
            Err(e) => form.error = Some(e),
        }
    }
    if !close && !modal.should_close() {
        *slot = Some(form);
    }
}

/// Look for proxies on every connected network as soon as the dialog opens, and list what
/// answered with one button each. Returns the one picked.
fn found_list(ui: &mut Ui, m: &mut Model) -> Option<Found> {
    if matches!(jobs::get(&m.phones), Job::Idle) {
        if m.is_demo() {
            // Demo mode never touches the network.
            *m.phones.lock().unwrap_or_else(|e| e.into_inner()) = Job::Done(vec![Found {
                link: "usb1".into(),
                network: Some("Second phone".into()),
                addr: "192.168.42.129:1080".parse().expect("valid address"),
                kind: ProxyKind::Socks5,
            }]);
        } else {
            jobs::start_scan(m.ctx.clone(), &m.phones);
        }
    }
    let job = jobs::get(&m.phones);
    let mut picked = None;
    match &job {
        Job::Idle | Job::Running(_) => {
            ui.horizontal(|ui| {
                ui.spinner();
                muted(ui, "Looking for a proxy on your connected networks…");
            });
        }
        Job::Failed(e) => {
            ui.colored_label(theme::bad(), format!("{}  {e}", icons::X_CIRCLE));
        }
        Job::Done(found) => {
            let taken: Vec<(String, u16)> = m
                .store
                .config
                .proxies
                .iter()
                .flat_map(|p| p.networks.iter().map(move |n| (n.clone(), p.port)))
                .collect();
            let fresh: Vec<&Found> = found
                .iter()
                .filter(|f| {
                    let key = f.network.clone().unwrap_or_else(|| f.link.clone());
                    !taken.contains(&(key, f.addr.port()))
                })
                .collect();
            if fresh.is_empty() {
                muted(
                    ui,
                    if found.is_empty() {
                        "No proxy answered at a connection's gateway. Check that the proxy app is running and the phone is connected, or set the proxy up by hand."
                    } else {
                        "Every proxy that answered is already added."
                    },
                );
            }
            for f in fresh {
                let network = f.network.clone().unwrap_or_else(|| f.link.clone());
                crate::widgets::card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(icons::CHECK_CIRCLE).color(theme::good()));
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(RichText::new(network_label(m, &network)).strong());
                            muted(
                                ui,
                                format!("{} proxy, port {}", f.kind.label(), f.addr.port()),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(primary_button(&format!("{}  Add", icons::PLUS)))
                                .clicked()
                            {
                                picked = Some(f.clone());
                            }
                        });
                    });
                });
            }
            if ui
                .add(secondary_button(&format!(
                    "{}  Look again",
                    icons::ARROW_CLOCKWISE
                )))
                .clicked()
            {
                jobs::reset(&m.phones);
            }
        }
    }
    picked
}

/// A form filled from a proxy that answered, named after its network.
fn from_found(m: &Model, f: &Found) -> Form {
    let network = f.network.clone().unwrap_or_else(|| f.link.clone());
    Form {
        name: network_label(m, &network),
        kind: f.kind,
        port: f.addr.port().to_string(),
        networks: vec![network],
        ..Form::new()
    }
}

fn by_hand(ui: &mut Ui, m: &mut Model, form: &mut Form, saved: &mut Saved) {
    ui.label(RichText::new("Which connection needs this proxy?").strong());
    muted(
        ui,
        "Tick the connections whose internet goes through this proxy. Their traffic is sent only to the proxy. Without a fixed address the proxy is looked for at the connection's gateway (the phone) each time it connects. Only tick networks you control.",
    );
    match networks(m, saved) {
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                muted(ui, "Reading your saved networks…");
            });
        }
        Some(list) if list.is_empty() => {
            muted(ui, "No saved networks found. Connect first.");
        }
        Some(list) => {
            egui::ScrollArea::vertical()
                .max_height(140.0)
                .show(ui, |ui| {
                    for (key, label, active) in list {
                        let mut ticked = form.networks.contains(&key);
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut ticked, label.as_str()).changed() {
                                if ticked {
                                    form.networks.push(key.clone());
                                } else {
                                    form.networks.retain(|n| *n != key);
                                }
                            }
                            if active {
                                ui.label(RichText::new("connected").small().color(theme::good()));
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
                    .hint_text("My phone")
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
            ui.label("Login");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut form.user)
                        .hint_text("user name (optional)")
                        .desired_width(150.0),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut form.pass)
                        .password(true)
                        .hint_text(if form.original.is_some() {
                            "password unchanged"
                        } else {
                            "password"
                        })
                        .desired_width(150.0),
                );
            });
            ui.end_row();
            ui.label("Fixed address");
            ui.add(
                egui::TextEdit::singleline(&mut form.fixed)
                    .hint_text("a proxy server not at the gateway, e.g. 10.0.0.8:3128")
                    .desired_width(300.0),
            );
            ui.end_row();
        });
}

/// Networks a phone proxy can sit on: phones on USB, then saved Wi-Fi and wired profiles, the
/// connected ones first. `(key, label, connected now)`; `None` while still reading.
fn networks(m: &Model, saved: &mut Saved) -> Option<Vec<(String, String, bool)>> {
    if !saved.started {
        saved.started = true;
        if m.is_demo() {
            *lock(&saved.list) = Some(demo_networks());
        } else {
            let slot = Arc::clone(&saved.list);
            let ctx = m.ctx.clone();
            std::thread::spawn(move || {
                *lock(&slot) = Some(sr_linux::identity::saved_networks());
                ctx.request_repaint();
            });
        }
    }
    let list = lock(&saved.list).clone()?;
    let mut out: Vec<(String, String, bool)> = Vec::new();
    if let Some(snap) = &m.snapshot {
        for l in snap.stats.iter().filter(|l| l.present && l.phone) {
            if let Some(key) = &l.network {
                out.push((
                    key.clone(),
                    format!("{} (USB)", network_label(m, key)),
                    true,
                ));
            }
        }
    }
    for n in list {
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

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn apply(m: &mut Model, form: &Form) -> Result<(), String> {
    let name = form.name.trim().to_owned();
    if name.is_empty() {
        return Err("Give the proxy a name.".into());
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
        return Err("Tick the connection that needs this proxy, or give a fixed address.".into());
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
        ("Phone hotspot", "802-11-wireless", "", false),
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
