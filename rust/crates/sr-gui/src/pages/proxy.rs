use eframe::egui::{self, RichText, Ui};
use sr_config::{ProxyConfig, ProxyKind};

use super::title;
use crate::icons;
use crate::jobs::{self, Job};
use crate::model::Model;
use crate::theme;
use crate::widgets::{card, dot, muted, pill, primary_button, setting_row};

#[derive(Default)]
pub struct State {
    listen: Option<String>,
    error: Option<String>,
    name: String,
    kind: ProxyKind,
    addr: String,
    networks: String,
    port: String,
    user: String,
    pass: String,
    form_error: Option<String>,
}

pub fn show(ui: &mut Ui, m: &mut Model, st: &mut State) {
    title(
        ui,
        "Proxy",
        "Spreads every new connection over all your links. Works on Linux, macOS and Windows, no admin rights.",
    );
    server_card(ui, m, st);
    usage_card(ui, m);
    phones_card(ui, m, st);
    scan_card(ui, m);
}

fn server_card(ui: &mut Ui, m: &mut Model, st: &mut State) {
    let default = m.store.config.proxy_listen.clone();
    let listen = st.listen.get_or_insert(default);
    card(ui, |ui| {
        let running = m.backend.proxy_listen().map(str::to_owned);
        ui.horizontal(|ui| {
            dot(
                ui,
                if running.is_some() {
                    theme::good()
                } else {
                    theme::muted()
                },
            );
            ui.label(RichText::new("Local proxy").size(15.0).strong());
            pill(
                ui,
                if running.is_some() {
                    "RUNNING"
                } else {
                    "STOPPED"
                },
                if running.is_some() {
                    theme::good()
                } else {
                    theme::muted()
                },
            );
        });
        ui.horizontal(|ui| {
            ui.label("Listen on");
            ui.add_enabled(
                running.is_none(),
                egui::TextEdit::singleline(listen).desired_width(200.0),
            );
            match &running {
                None => {
                    if ui.add(primary_button("Start proxy")).clicked() {
                        st.error = m.backend.start_proxy(listen).err();
                    }
                }
                Some(_) => {
                    if ui.button("Stop").clicked() {
                        m.backend.stop_proxy();
                        st.error = None;
                    }
                }
            }
        });
        if let Some(e) = &st.error {
            ui.colored_label(theme::bad(), e);
        }
        let mut auto = m.store.config.proxy_autostart;
        if setting_row(
            ui,
            &mut auto,
            "Start with the app",
            "The proxy is ready as soon as Smart Routing opens.",
        ) {
            m.store.config.proxy_autostart = auto;
            m.store.save();
        }
    });
}

fn scan_card(ui: &mut Ui, m: &mut Model) {
    card(ui, |ui| {
        ui.label(RichText::new("Find my phone").size(15.0).strong());
        muted(
            ui,
            "Turn on USB or Wi-Fi tethering and a proxy app on the phone, then scan. Nothing is used until you add it.",
        );
        let job = jobs::get(&m.phones);
        ui.horizontal(|ui| {
            let busy = matches!(job, Job::Running(_));
            if ui
                .add_enabled(
                    !busy,
                    primary_button(&format!("{}  Scan my connections", icons::MAGNIFYING_GLASS)),
                )
                .clicked()
            {
                jobs::start_scan(m.ctx.clone(), &m.phones);
            }
            if busy {
                ui.spinner();
            }
        });
        let Job::Done(found) = job else {
            return;
        };
        if found.is_empty() {
            muted(ui, "No proxy answered. Check the proxy app is running and the phone is connected, then scan again.");
        }
        for f in found {
            let known = m.store.config.proxies.iter().any(|p| {
                p.addr == Some(f.addr)
                    || p.networks.contains(&f.link)
                    || f.network.as_ref().is_some_and(|n| p.networks.contains(n))
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(&f.link).strong());
                let via = f
                    .network
                    .as_deref()
                    .map_or_else(String::new, |n| format!(" · {n}"));
                muted(ui, format!("{} · {}{via}", f.kind.label(), f.addr));
                if known {
                    muted(ui, "added");
                } else if ui.add(primary_button("Add")).clicked() {
                    m.store.config.proxies.push(ProxyConfig {
                        name: f.link.clone(),
                        kind: f.kind,
                        networks: vec![f.network.clone().unwrap_or_else(|| f.link.clone())],
                        port: f.addr.port(),
                        addr: None,
                        user: None,
                        pass: None,
                        via: None,
                    });
                    m.store.save();
                }
            });
        }
        if m.backend.proxy_listen().is_some() && !m.store.config.proxies.is_empty() {
            muted(ui, "Stop and start the proxy to use added phones.");
        }
    });
}

fn usage_card(ui: &mut Ui, m: &Model) {
    let addr = m
        .backend
        .proxy_listen()
        .unwrap_or(&m.store.config.proxy_listen)
        .to_owned();
    card(ui, |ui| {
        ui.label(RichText::new("How to use it").size(15.0).strong());
        muted(
            ui,
            "Browsers: set a SOCKS5 proxy with this address and tick \"Proxy DNS\". Every new tab then uses all links.",
        );
        for (label, text) in [
            ("SOCKS5 address", addr.clone()),
            ("HTTP proxy", format!("http_proxy=http://{addr}")),
            ("Terminal", format!("export ALL_PROXY=socks5h://{addr}")),
            (
                "curl",
                format!("curl --proxy socks5h://{addr} https://example.com"),
            ),
            ("Live stats", format!("http://{addr}/stats")),
        ] {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [110.0, 20.0],
                    egui::Label::new(RichText::new(label).color(theme::muted())),
                );
                ui.label(RichText::new(&text).monospace());
                if ui.small_button("Copy").clicked() {
                    ui.ctx().copy_text(text);
                }
            });
        }
    });
}

fn phones_card(ui: &mut Ui, m: &mut Model, st: &mut State) {
    card(ui, |ui| {
        ui.label(
            RichText::new("Phone and other upstream proxies")
                .size(15.0)
                .strong(),
        );
        muted(
            ui,
            "Share your phone's mobile data: turn on a SOCKS5 or HTTP proxy app on the phone and add it here. Restart the proxy to apply changes.",
        );
        let mut remove = None;
        for (i, p) in m.store.config.proxies.iter().enumerate() {
            ui.horizontal(|ui| {
                pill(ui, "PHONE", theme::accent());
                ui.label(RichText::new(&p.name).strong());
                let where_ = p.addr.map_or_else(
                    || format!("on {}", p.networks.join(", ")),
                    |a| a.to_string(),
                );
                muted(ui, format!("{} · {}", p.kind.label(), where_));
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            m.store.config.proxies.remove(i);
            m.store.save();
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut st.name)
                    .hint_text("name")
                    .desired_width(90.0),
            );
            egui::ComboBox::from_id_salt("kind")
                .selected_text(if st.kind == ProxyKind::Socks5 {
                    "SOCKS5"
                } else {
                    "HTTP"
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.kind, ProxyKind::Socks5, "SOCKS5");
                    ui.selectable_value(&mut st.kind, ProxyKind::Http, "HTTP");
                });
            ui.add(
                egui::TextEdit::singleline(&mut st.addr)
                    .hint_text("192.168.42.129:1080")
                    .desired_width(170.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut st.networks)
                    .hint_text("or trusted networks, comma separated")
                    .desired_width(220.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut st.port)
                    .hint_text("port (1080)")
                    .desired_width(80.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut st.user)
                    .hint_text("user (optional)")
                    .desired_width(110.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut st.pass)
                    .password(true)
                    .hint_text("password")
                    .desired_width(110.0),
            );
            if ui.add(primary_button("Add")).clicked() {
                st.form_error = add_proxy(m, st).err();
            }
        });
        if let Some(e) = &st.form_error {
            ui.colored_label(theme::bad(), e);
        }
    });
}

fn add_proxy(m: &mut Model, st: &mut State) -> Result<(), String> {
    let name = st.name.trim().to_owned();
    if name.is_empty() {
        return Err("Give it a name.".into());
    }
    if m.store.config.proxies.iter().any(|p| p.name == name) {
        return Err(format!("There is already a proxy called {name}."));
    }
    let networks: Vec<String> = st
        .networks
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let (addr, port) = if networks.is_empty() {
        let addr: std::net::SocketAddr = st.addr.trim().parse().map_err(|_| {
            "Give an address like 192.168.42.129:1080, or a trusted network.".to_owned()
        })?;
        (Some(addr), addr.port())
    } else {
        let port = st
            .port
            .trim()
            .parse()
            .unwrap_or(sr_config::DEFAULT_PROXY_PORT);
        (None, port)
    };
    let some = |s: &str| (!s.is_empty()).then(|| s.to_owned());
    m.store.config.proxies.push(ProxyConfig {
        name,
        kind: st.kind,
        networks,
        port,
        addr,
        user: some(&st.user),
        pass: some(&st.pass),
        via: None,
    });
    m.store.save();
    *st = State {
        listen: st.listen.take(),
        ..State::default()
    };
    Ok(())
}
