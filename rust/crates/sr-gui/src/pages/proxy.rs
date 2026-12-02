//! Proxy: connections that reach the internet only through a proxy (a phone's proxy app sharing
//! its mobile data or VPN, an office proxy), and the optional local proxy apps can be pointed at.

mod dialog;

use eframe::egui::{self, RichText, Ui};
use sr_api::LinkSnapshot;
use sr_config::ProxyConfig;

use super::title;
use crate::icons;
use crate::jobs;
use crate::model::Model;
use crate::proxy_view::{self, Line};
use crate::theme;
use crate::view::{mbit, Tone};
use crate::widgets::{
    card, danger_button, muted, primary_button, secondary_button, section, setting_row, toggle,
    tone_color,
};

#[derive(Default)]
pub struct State {
    listen: Option<String>,
    error: Option<String>,
    form: Option<dialog::Form>,
    saved: dialog::Saved,
    /// The proxy whose Remove was clicked once; a second click removes it.
    removing: Option<String>,
}

pub fn show(ui: &mut Ui, m: &mut Model, st: &mut State) {
    title(
        ui,
        "Proxy",
        "Use a connection that only works through a proxy, such as a phone sharing its mobile data or its VPN with a proxy app.",
    );
    phones(ui, m, st);
    local(ui, m, st);
    dialog::show(ui, m, &mut st.form, &mut st.saved);
}

/// A network key in words: a USB phone by its name, a saved network by its own name.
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

fn open_add(m: &mut Model, st: &mut State) {
    // Look afresh each time the dialog opens: the phone may have just been plugged in.
    jobs::reset(&m.phones);
    st.form = Some(dialog::Form::new());
}

fn phones(ui: &mut Ui, m: &mut Model, st: &mut State) {
    let list = m.store.config.proxies.clone();
    section(
        ui,
        "Connections through a proxy",
        Some("Some connections give internet only through a proxy: a phone running a proxy app such as EasyProxy, which shares its mobile data or the VPN running on it, or a network with a proxy server. Add the proxy here and Smart Routing sends that connection's traffic through it, as one more connection next to the others. It finds the proxy by itself whenever the connection comes back."),
        |ui| {
            if list.is_empty() {
                ui.add_space(4.0);
                muted(ui, "No proxy yet. Start the proxy app on the phone (or note your network's proxy address), connect, then add it.");
                ui.add_space(6.0);
            }
            for p in &list {
                phone_card(ui, m, st, p);
                ui.add_space(6.0);
            }
            if ui
                .add(primary_button(&format!("{}  Add a proxy", icons::PLUS)))
                .clicked()
            {
                open_add(m, st);
            }
        },
    );
}

fn phone_card(ui: &mut Ui, m: &mut Model, st: &mut State, p: &ProxyConfig) {
    let enabled = m.store.config.enabled_for(None, &p.name);
    let snap = m.snapshot.as_ref();
    let status = snap.and_then(|s| s.proxies.iter().find(|x| x.name == p.name));
    let slot: Option<&LinkSnapshot> =
        snap.and_then(|s| s.stats.iter().find(|l| l.name == p.name && l.present));
    let names = |key: &str| network_label(m, key);
    let line = proxy_view::status_line(enabled, status, slot, &names);
    let networks: Vec<String> = p.networks.iter().map(|n| network_label(m, n)).collect();
    let finding = proxy_view::finding(p.addr, &networks);
    let checked = status.map(|s| proxy_view::ago(sr_daemon::service::unix_now() - s.checked));
    let rates = slot
        .filter(|_| line.tone == Some(Tone::Good))
        .map(|s| (mbit(s.rate_in), mbit(s.rate_out)));
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(icons::DEVICE_MOBILE)
                    .size(22.0)
                    .color(if enabled {
                        theme::swatch("amber")
                    } else {
                        theme::muted()
                    }),
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&p.name).font(egui::FontId::new(15.5, theme::semibold())),
                    );
                    muted(ui, format!("{} · port {}", p.kind.label(), p.port));
                });
                status_row(ui, &line);
                if let Some((down, up)) = rates {
                    ui.label(
                        RichText::new(format!(
                            "{} {down:.1}   {} {up:.1} Mbit/s",
                            icons::ARROW_DOWN,
                            icons::ARROW_UP
                        ))
                        .small()
                        .color(theme::muted()),
                    );
                }
                detect_row(ui, enabled, &finding, checked.as_deref());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                let mut on = enabled;
                let r = toggle(ui, &mut on).on_hover_text(if on {
                    "In use. Switch off to stop using it and share its connection directly."
                } else {
                    "Off. Switch on to look for it and use it."
                });
                if r.changed() {
                    m.store.config.set_enabled(&p.name, on);
                    m.store.save();
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            // In line with the name and status above, past the phone icon.
            ui.add_space(30.0);
            if ui
                .add(secondary_button(&format!("{}  Edit", icons::PENCIL_SIMPLE)))
                .clicked()
            {
                st.form = Some(dialog::Form::edit(p));
            }
            let confirming = st.removing.as_deref() == Some(p.name.as_str());
            if ui
                .add(danger_button(if confirming {
                    "Click again to remove"
                } else {
                    "Remove"
                }))
                .clicked()
            {
                if confirming {
                    m.store.config.proxies.retain(|x| x.name != p.name);
                    m.store.save();
                    st.removing = None;
                } else {
                    st.removing = Some(p.name.clone());
                }
            }
        });
    });
}

/// The state with an icon and words, so it never relies on colour alone, and what to do.
fn status_row(ui: &mut Ui, line: &Line) {
    let (icon, color) = match line.tone {
        Some(Tone::Good) => (icons::CHECK_CIRCLE, theme::good()),
        Some(t @ Tone::Warn) => (icons::WARNING, tone_color(t)),
        Some(t @ Tone::Bad) => (icons::X_CIRCLE, tone_color(t)),
        None => (icons::INFO, theme::muted()),
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(icon).color(color));
        ui.label(RichText::new(&line.text).color(color).strong());
    });
    if let Some(hint) = &line.hint {
        muted(ui, hint);
    }
}

/// The auto-detect indicator: how the proxy is found and when the service last looked.
fn detect_row(ui: &mut Ui, enabled: bool, finding: &str, checked: Option<&str>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let color = if enabled {
            theme::accent()
        } else {
            theme::muted()
        };
        ui.label(RichText::new(icons::MAGNIFYING_GLASS).small().color(color));
        ui.label(RichText::new(finding).small().color(color));
        if let (true, Some(when)) = (enabled, checked) {
            ui.label(
                RichText::new(format!("· checked {when}"))
                    .small()
                    .color(theme::muted()),
            );
        }
    });
}

fn local(ui: &mut Ui, m: &mut Model, st: &mut State) {
    let default = m.store.config.proxy_listen.clone();
    let listen = st.listen.get_or_insert(default).clone();
    let running = m.backend.proxy_listen().map(str::to_owned);
    section(
        ui,
        "Local proxy (optional)",
        Some("A proxy on this computer, for one app at a time. You do not need it for the proxies above, and VPN mode or Route mode already covers every app. Use it to spread one browser or app over every connection without the background service or admin rights."),
        |ui| {
            ui.horizontal(|ui| {
                let mut on = running.is_some();
                if toggle(ui, &mut on).changed() {
                    st.error = None;
                    if on {
                        st.error = m.backend.start_proxy(&listen).err();
                    } else {
                        m.backend.stop_proxy();
                    }
                    // The switch is remembered: the proxy comes back when Smart Routing starts.
                    let started = on && st.error.is_none();
                    if m.store.config.proxy_autostart != started
                        || (started && m.store.config.proxy_listen != listen)
                    {
                        m.store.config.proxy_autostart = started;
                        if started {
                            m.store.config.proxy_listen = listen.clone();
                        }
                        m.store.save();
                    }
                }
                let (icon, color, text) = match &running {
                    Some(addr) => (icons::CHECK_CIRCLE, theme::good(), format!("On at {addr}")),
                    None => (icons::STOP, theme::muted(), "Off".to_owned()),
                };
                ui.label(RichText::new(icon).color(color));
                ui.label(RichText::new(text).color(color).strong());
                if let Some(addr) = &running {
                    if ui.small_button(icons::COPY).on_hover_text("Copy the address").clicked() {
                        ui.ctx().copy_text(addr.clone());
                    }
                }
            });
            if let Some(e) = &st.error {
                ui.colored_label(theme::bad(), format!("{}  {e}", icons::X_CIRCLE));
            }
            egui::CollapsingHeader::new("More options")
                .id_salt("proxy-more")
                .show(ui, |ui| more(ui, m, st, running.as_deref()));
        },
    );
}

fn more(ui: &mut Ui, m: &mut Model, st: &mut State, running: Option<&str>) {
    let listen = st.listen.get_or_insert_with(String::new);
    ui.horizontal(|ui| {
        ui.label("Address");
        ui.add_enabled(
            running.is_none(),
            egui::TextEdit::singleline(listen).desired_width(200.0),
        );
        if running.is_some() {
            muted(ui, "Switch the proxy off to change it.");
        }
    });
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
    ui.add_space(6.0);
    let addr = running.map_or_else(|| listen.clone(), str::to_owned);
    howto(ui, &addr);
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
