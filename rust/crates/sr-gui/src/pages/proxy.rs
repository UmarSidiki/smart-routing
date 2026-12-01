use eframe::egui::{self, RichText, Ui};
use sr_config::{ProxyConfig, ProxyKind};

use super::title;
use crate::model::Model;
use crate::theme;
use crate::widgets::{card, dot, muted, pill, primary_button};

#[derive(Default)]
pub struct State {
    listen: Option<String>,
    error: Option<String>,
    name: String,
    kind: ProxyKind,
    addr: String,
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
                muted(ui, format!("{:?} · {}", p.kind, p.addr));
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
    let addr = st.addr.trim().parse().map_err(|_| {
        "Address must look like 192.168.42.129:1080 (an IP, a colon and a port).".to_owned()
    })?;
    let some = |s: &str| (!s.is_empty()).then(|| s.to_owned());
    m.store.config.proxies.push(ProxyConfig {
        name,
        kind: st.kind,
        addr,
        user: some(&st.user),
        pass: some(&st.pass),
    });
    m.store.save();
    *st = State {
        listen: st.listen.take(),
        ..State::default()
    };
    Ok(())
}
