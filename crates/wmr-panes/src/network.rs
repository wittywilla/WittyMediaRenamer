//! Servers: adding them, trying them, and choosing folders and files on them.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{
    self, Align, Color32, Frame, Key, Layout, Margin, Response, RichText, ScrollArea, Sense, Stroke, Ui, vec2,
};
use witty_netfs::{Scheme, Site, disk};
use wmr_core::settings::Settings;
use wmr_ui::theme::{Icon, bold, colors, font, icon};
use wmr_ui::widgets::{callout, check, cut, edit, icon_button, named, note};

/// What the window asks of the app.
#[derive(Debug, Default, PartialEq)]
pub struct Asked {
    /// The servers changed: save the settings.
    pub changed: bool,
    pub add: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
struct Row {
    path: PathBuf,
    name: String,
    dir: bool,
    len: u64,
    on: bool,
}

enum News {
    Listed(PathBuf, Result<Vec<Row>, String>),
    Tried(Site, Result<usize, String>),
}

#[derive(Default)]
struct Edit {
    /// Which server is changed, or a new one.
    of: Option<usize>,
    site: Site,
    port: String,
    ids: (String, String),
    trying: bool,
    result: Option<Result<String, String>>,
    /// A password was kept from before. It is used, but never shown again.
    kept: bool,
    /// What is typed now is shown.
    seen: bool,
    more: bool,
    /// A key the server showed, to be trusted or not.
    key: String,
    /// Close when it works.
    save: bool,
}

struct Browse {
    site: usize,
    dir: PathBuf,
    rows: Result<Vec<Row>, String>,
    busy: bool,
    find: String,
}

#[derive(Default)]
pub struct Network {
    pub open: bool,
    edit: Option<Edit>,
    browse: Option<Browse>,
    remove: Option<usize>,
    news: Option<Receiver<News>>,
}

impl Edit {
    fn touched(&self, st: &Settings) -> bool {
        match self.of.and_then(|i| st.sites.get(i)) {
            Some(s) => *s != self.site,
            None => self.site != Site::default(),
        }
    }
}

fn work(ctx: &egui::Context, f: impl FnOnce() -> News + Send + 'static) -> Receiver<News> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(f());
        ctx.request_repaint();
    });
    rx
}

fn list(dir: PathBuf) -> News {
    let rows = disk::read_dir(&dir).map_err(|e| e.to_string()).map(|all| {
        let mut v: Vec<Row> = all
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                let name = e.file_name().to_string_lossy().into_owned();
                (!name.starts_with('.')).then(|| Row { path: e.path(), name, dir: m.is_dir(), len: m.len(), on: false })
            })
            .collect();
        v.sort_by_cached_key(|r| (!r.dir, wmr_core::job::natural(&r.name)));
        v
    });
    News::Listed(dir, rows)
}

pub fn size(n: u64) -> String {
    let mut v = n as f64;
    for u in ["B", "KB", "MB", "GB"] {
        if v < 1000.0 {
            return if u == "B" { format!("{n} B") } else { format!("{v:.1} {u}") };
        }
        v /= 1000.0;
    }
    format!("{v:.1} TB")
}

fn big(ui: &mut Ui, text: &str, strong: bool, on: bool) -> Response {
    let k = colors(ui);
    let c = if !on {
        k.faint
    } else if strong {
        Color32::WHITE
    } else {
        k.text
    };
    let t = RichText::new(text).font(if strong { bold(15.0) } else { font(14.0) }).color(c);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 16.0;
        let fill = if on && strong { k.accent } else { k.raised };
        ui.add_enabled(
            on,
            egui::Button::new(t).fill(fill).stroke(Stroke::NONE).corner_radius(8).min_size(vec2(0.0, 38.0)),
        )
    })
    .inner
}

/// A label, and what belongs to it.
fn field<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        ui.allocate_ui_with_layout(vec2(150.0, 30.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(150.0);
            ui.label(RichText::new(label).color(colors(ui).dim));
        });
        add(ui)
    })
    .inner
}

fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let k = colors(ui);
    Frame::new()
        .fill(k.raised)
        .corner_radius(10)
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// What went wrong, in plain words, and what to try. What the server said comes last, for who can use it.
fn plain(why: &str, s: &Site) -> (&'static str, String, bool) {
    let has = |all: &[&str]| all.iter().any(|x| why.contains(x));
    let shared = if s.scheme == Scheme::Nfs { "NFS" } else { "Windows file sharing (SMB)" };
    if has(&["not the one you trusted"]) {
        let t = "If you set the server up again, that is why: remove it from this list and add it once more. If you didn't, don't connect, because another computer may be posing as it.";
        ("This may not be your server", t.into(), true)
    } else if has(&["certificate", "secure connection"]) {
        let t = "Many a NAS at home vouches only for itself. If this is yours, open More and tick “Accept a self-signed certificate”.";
        ("The app can't tell if this is really your server", t.into(), true)
    } else if has(&["key file"]) {
        (
            "The key file can't be used",
            "Choose the private key, not the one that ends in .pub. If it has a passphrase, type that as well.".into(),
            true,
        )
    } else if has(&["name or password", "Signing in failed"]) {
        let t = "Use the account you have on the server itself, not the one of this computer. Capital letters count.";
        ("The user name or password isn't right", t.into(), false)
    } else if has(&["may not do that", "didn't open"]) {
        let t =
            "Allow this account to read and change the folder in the server's own settings, or use another account.";
        ("This account isn't allowed in there", t.into(), true)
    } else if has(&["no share called", "no folder", "not found", "NotFound"]) {
        (
            "There is no such folder on the server",
            "Open More and leave the folder empty: you can then pick it from a list.".into(),
            true,
        )
    } else if has(&["another address"]) {
        ("The server has moved to another address", "Type the new address instead.".into(), true)
    } else if has(&["isn't WebDAV", "can't do that", "connection was lost", "hung up", "answer can't be read"]) {
        let t = "It answered, but not as expected. Open More and check the kind of server and the port.";
        ("The server doesn't understand the app", t.into(), true)
    } else if has(&["can't be reached", "stopped answering"]) {
        let t = match s.scheme {
            Scheme::Smb | Scheme::Nfs => format!(
                "Check that it is on, and in the same network as this computer. Try its number, such as 192.168.1.20, instead of its name. In its settings, {shared} has to be turned on."
            ),
            _ => "Check that it is on and that the address is right. Its number, such as 192.168.1.20, may work where its name doesn't.".into(),
        };
        ("The server doesn't answer", t, true)
    } else {
        ("That didn't work", "Try again. If it goes on, look at the server's own settings.".into(), true)
    }
}

/// Words about what went wrong. A password in what the server said is left out with all of it.
fn trouble(ui: &mut Ui, why: &str, s: &Site) {
    let (head, tip, said) = plain(why, s);
    ui.label(RichText::new(head).font(bold(14.0)));
    ui.add(egui::Label::new(RichText::new(tip).size(13.0)).wrap());
    if said && (s.password.is_empty() || !why.contains(&s.password)) {
        note(ui, &format!("Details: {why}"));
    }
}

/// `smb://nas/Videos`, `\\nas\Videos` and the like, pasted as an address, say more than the address. A name and a password in
/// it are taken out, so that they don't stay in sight.
fn address(s: &mut Site, port: &mut String) {
    let t = s.host.trim().replace('\\', "/");
    let (kind, rest) = match t.split_once("://") {
        Some((k, rest)) => {
            let k = match k.to_lowercase().as_str() {
                "http" => Some(Scheme::Dav),
                "https" => Some(Scheme::Davs),
                k => Scheme::ALL.into_iter().find(|x| x.key() == k),
            };
            (k, rest.to_owned())
        }
        None if t.starts_with("//") => (Some(Scheme::Smb), t.trim_start_matches('/').to_owned()),
        None => return,
    };
    let Some(kind) = kind else { return };
    let (host, path) = rest.split_once('/').unwrap_or((&rest, ""));
    // Still being typed.
    if host.is_empty() {
        return;
    }
    s.scheme = kind;
    let (user, host) = host.rsplit_once('@').map_or((None, host), |(u, h)| (Some(u), h));
    if let Some(u) = user {
        let (name, pass) = u.split_once(':').unwrap_or((u, ""));
        s.user = name.to_owned();
        if !pass.is_empty() {
            s.password = pass.to_owned();
        }
    }
    let host = match host.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') && p.parse::<u16>().is_ok() => {
            *port = p.to_owned();
            h
        }
        _ => host,
    };
    if !path.is_empty() {
        s.path = path.to_owned();
    }
    s.host = host.to_owned();
}

impl Network {
    /// Shows the window while `open`.
    pub fn show(&mut self, ctx: &egui::Context, st: &mut Settings) -> Asked {
        let mut asked = Asked::default();
        self.listen(ctx, st, &mut asked);
        if !self.open {
            return asked;
        }
        // The first server is asked for at once.
        if st.sites.is_empty() && self.edit.is_none() {
            self.edit = Some(Edit::default());
        }
        let area = ctx.content_rect().size();
        let style = ctx.global_style();
        let k = if style.visuals.dark_mode { wmr_ui::theme::DARK } else { wmr_ui::theme::LIGHT };
        let sheet = Frame::popup(&style).fill(k.bg).stroke(Stroke::new(1.0, k.line)).corner_radius(14).inner_margin(22);
        let first = st.sites.is_empty();
        let mut cross = false;
        let m = egui::Modal::new(egui::Id::unique("network")).frame(sheet).show(ctx, |ui| {
            ui.set_width(if first { 560.0 } else { (area.x - 120.0).clamp(480.0, 880.0) });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if first { "Connect to your NAS or server" } else { "Servers" }).font(bold(22.0)),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cross = icon_button(ui, Icon::Cross, "Close").clicked()
                });
            });
            if first {
                note_big(ui, "Work on files on another computer as if they were on this one.");
                ui.add_space(8.0);
                self.form(ui, st, (area.y - 230.0).clamp(160.0, 560.0));
                return;
            }
            ui.add_space(8.0);
            let h = (area.y - 150.0).clamp(300.0, 540.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.allocate_ui_with_layout(vec2(200.0, h), Layout::top_down_justified(Align::Min), |ui| {
                    ui.set_width(200.0);
                    self.servers(ui, st);
                });
                ui.vertical(|ui| {
                    ui.set_height(h);
                    if self.edit.is_some() {
                        self.form(ui, st, h - 50.0);
                    } else if self.browse.is_some() {
                        self.files(ui, st, &mut asked);
                    } else {
                        card(ui, |ui| {
                            ui.label(RichText::new("Choose a server").font(bold(16.0)));
                            note_big(ui, "Its folders open here. Then add files or whole folders to the list.");
                        });
                    }
                });
            });
        });
        wmr_ui::tour::put(ctx, "network", m.response.rect);
        // Escape or a click outside doesn't throw away what was typed.
        if m.should_close() {
            match &self.edit {
                Some(e) if e.touched(st) || e.trying => {}
                Some(_) if !first => self.edit = None,
                _ => cross = true,
            }
        }
        if cross {
            self.edit = None;
            self.open = false;
        }
        self.confirm(ctx, st, &mut asked);
        if !asked.add.is_empty() {
            self.open = false;
        }
        asked
    }

    fn listen(&mut self, ctx: &egui::Context, st: &mut Settings, asked: &mut Asked) {
        let Some(n) = self.news.as_ref().and_then(|r| r.try_recv().ok()) else { return };
        self.news = None;
        match n {
            News::Listed(dir, rows) => {
                if let Some(b) = self.browse.as_mut().filter(|b| b.dir == dir) {
                    b.rows = rows;
                    b.busy = false;
                }
            }
            News::Tried(site, r) => {
                let Some(e) = self.edit.as_mut().filter(|e| e.site == site) else {
                    // It was changed while it was tried: that answer is about something else.
                    if let Some(e) = &mut self.edit {
                        e.trying = false;
                    }
                    return;
                };
                e.trying = false;
                match r {
                    Ok(_) if e.save => {
                        let e = std::mem::take(e);
                        self.edit = None;
                        let at = match e.of.filter(|i| *i < st.sites.len()) {
                            Some(i) => {
                                st.sites[i] = e.site;
                                i
                            }
                            None => {
                                st.sites.push(e.site);
                                st.sites.len() - 1
                            }
                        };
                        witty_netfs::set_sites(st.sites.clone());
                        asked.changed = true;
                        self.go(ctx, at, st.sites[at].root());
                    }
                    Ok(n) => {
                        let s = if n == 1 { "" } else { "s" };
                        e.result = Some(Ok(format!("It works: {n} item{s} in the first folder")));
                    }
                    Err(why) => match why.strip_prefix(witty_netfs::UNKNOWN_KEY) {
                        Some(k) => e.key = k.to_owned(),
                        None => {
                            e.save = false;
                            e.result = Some(Err(why));
                        }
                    },
                }
            }
        }
    }

    fn go(&mut self, ctx: &egui::Context, site: usize, dir: PathBuf) {
        self.edit = None;
        self.browse = Some(Browse { site, dir: dir.clone(), rows: Ok(Vec::new()), busy: true, find: String::new() });
        self.news = Some(work(ctx, move || list(dir)));
    }

    fn servers(&mut self, ui: &mut Ui, st: &Settings) {
        let k = colors(ui);
        let mut go = None;
        ScrollArea::vertical()
            .id_salt("servers")
            .max_height(ui.available_height() - 48.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (i, s) in st.sites.iter().enumerate() {
                    let on = match &self.edit {
                        Some(e) => e.of == Some(i),
                        None => self.browse.as_ref().is_some_and(|b| b.site == i),
                    };
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                    let name = if s.name.is_empty() { &s.host } else { &s.name };
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
                    if on || resp.hovered() || resp.has_focus() {
                        ui.painter().rect_filled(r, 8.0, if on { k.raised } else { k.hover });
                    }
                    let p = ui.painter().with_clip_rect(r.shrink2(vec2(8.0, 0.0)));
                    let at = r.left_top() + vec2(12.0, 7.0);
                    p.text(at, egui::Align2::LEFT_TOP, name, bold(14.0), k.text);
                    let below = if s.name.is_empty() {
                        s.scheme.key().to_uppercase()
                    } else {
                        format!("{} · {}", s.scheme.key().to_uppercase(), s.host)
                    };
                    p.text(at + vec2(0.0, 18.0), egui::Align2::LEFT_TOP, below, font(12.0), k.dim);
                    if resp.clicked() {
                        go = Some(i);
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Change…").clicked() {
                            self.change(i, s);
                        }
                        if ui.button("Remove…").clicked() {
                            self.remove = Some(i);
                        }
                    });
                }
            });
        if let Some(i) = go {
            self.go(ui.ctx(), i, st.sites[i].root());
        }
        if big(ui, "Add a server", false, true).clicked() {
            self.edit = Some(Edit::default());
        }
    }

    fn change(&mut self, i: usize, s: &Site) {
        self.edit = Some(Edit {
            of: Some(i),
            site: s.clone(),
            port: if s.port == 0 { String::new() } else { s.port.to_string() },
            ids: (s.uid.to_string(), s.gid.to_string()),
            kept: !s.password.is_empty(),
            // What was set there before is not hidden.
            more: s.scheme != Scheme::Smb || s.port != 0 || !s.domain.is_empty(),
            ..Edit::default()
        });
    }

    /// The few things every server needs, and the rest under More.
    fn form(&mut self, ui: &mut Ui, st: &Settings, high: f32) {
        let k = colors(ui);
        let mut close = false;
        let mut attempt = false;
        let mut remove = None;
        let Some(e) = &mut self.edit else { return };
        let before = e.site.clone();
        ScrollArea::vertical().id_salt("form").max_height(high).auto_shrink([false, true]).show(ui, |ui| {
            if !st.sites.is_empty() {
                ui.label(RichText::new(if e.of.is_some() { "Change this server" } else { "Add a server" }).font(bold(16.0)));
                ui.add_space(4.0);
            }
            let s = &mut e.site;
            card(ui, |ui| {
                let wide = (ui.available_width() - 160.0).clamp(160.0, 360.0);
                let line = |ui: &mut Ui, name: &str, v: &mut String, hint: &str| {
                    field(ui, name, |ui| {
                        let r = ui.add(edit(v).hint_text(hint).min_size(vec2(0.0, 30.0)).desired_width(wide));
                        named(&r, name);
                        r.changed()
                    })
                };
                ui.spacing_mut().item_spacing.y = 6.0;
                if line(ui, "Address", &mut s.host, "nas.local or 192.168.1.20") {
                    address(s, &mut e.port);
                    if s.password != before.password {
                        e.kept = true;
                    }
                }
                if s.scheme != Scheme::Nfs {
                    line(ui, "User name", &mut s.user, "your name on the server");
                    let pass = if s.key_file.trim().is_empty() { "Password" } else { "Key's passphrase" };
                    field(ui, pass, |ui| {
                        if e.kept {
                            ui.label(RichText::new("Kept, and not shown").color(k.dim));
                            if ui.button("Type another").clicked() {
                                e.kept = false;
                                s.password.clear();
                            }
                        } else {
                            let r = ui.add(edit(&mut s.password).password(!e.seen).min_size(vec2(0.0, 30.0)).desired_width(wide - 58.0));
                            named(&r, pass);
                            if ui.button(if e.seen { "Hide" } else { "Show" }).on_hover_text("Shows what you typed just now").clicked() {
                                e.seen = !e.seen;
                            }
                        }
                    });
                }
                let more = &mut e.more;
                let g = ui.painter().layout_no_wrap("More".into(), bold(14.0), k.text);
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, *more, "More"));
                if resp.clicked() {
                    *more = !*more;
                }
                if resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(r.expand2(vec2(8.0, 0.0)), 6.0, k.line);
                }
                let mark = egui::Rect::from_center_size(r.left_center() + vec2(6.0, 0.0), vec2(11.0, 11.0));
                icon(ui.painter(), mark, if *more { Icon::Open } else { Icon::Shut }, k.dim);
                let x = r.left() + 22.0 + g.size().x + 12.0;
                ui.painter().galley(egui::pos2(r.left() + 22.0, r.center().y - g.size().y / 2.0), g, k.text);
                if !*more {
                    let set = if s.path.trim().is_empty() { "you pick the folder next".to_owned() } else { s.path.clone() };
                    let p = ui.painter().with_clip_rect(r);
                    p.text(egui::pos2(x, r.center().y), egui::Align2::LEFT_CENTER, format!("{}, {set}", s.scheme.label()), font(12.5), k.dim);
                    return;
                }
                field(ui, "Kind of server", |ui| {
                    let r = egui::ComboBox::from_id_salt("scheme").width(wide).selected_text(s.scheme.label()).show_ui(ui, |ui| {
                        for x in Scheme::ALL {
                            ui.selectable_value(&mut s.scheme, x, x.label()).on_hover_text(about(x));
                        }
                    });
                    named(&r.response, "Kind of server");
                });
                let (what, hint) = match s.scheme {
                    Scheme::Smb => ("Share and folder", "leave empty to pick from a list"),
                    Scheme::Nfs => ("Export and folder", "leave empty to pick from a list"),
                    _ => ("Folder", "leave empty for the top"),
                };
                line(ui, what, &mut s.path, hint);
                line(ui, "Name in this list", &mut s.name, "optional");
                if s.scheme == Scheme::Nfs {
                    field(ui, "User and group number", |ui| {
                        for (v, name) in [(&mut e.ids.0, "User number"), (&mut e.ids.1, "Group number")] {
                            let r = ui.add(edit(v).min_size(vec2(0.0, 30.0)).desired_width(60.0));
                            named(&r, name);
                        }
                    });
                    s.uid = e.ids.0.trim().parse().unwrap_or(0);
                    s.gid = e.ids.1.trim().parse().unwrap_or(0);
                }
                if s.scheme == Scheme::Sftp {
                    field(ui, "Key file", |ui| {
                        let r = ui.add(edit(&mut s.key_file).hint_text("optional").min_size(vec2(0.0, 30.0)).desired_width(wide - 76.0));
                        named(&r, "Key file");
                        if ui.button("Choose").clicked()
                            && let Some(p) = rfd::FileDialog::new().pick_file()
                        {
                            s.key_file = p.to_string_lossy().into_owned();
                        }
                    });
                }
                if s.scheme == Scheme::Smb {
                    line(ui, "Domain", &mut s.domain, "rarely needed");
                }
                field(ui, "Port", |ui| {
                    let usual = s.scheme.port().to_string();
                    let r = ui.add(edit(&mut e.port).hint_text(usual).min_size(vec2(0.0, 30.0)).desired_width(80.0));
                    named(&r, "Port");
                });
                if matches!(s.scheme, Scheme::Ftps | Scheme::Davs) {
                    field(ui, "Certificate", |ui| check(ui, &mut s.any_certificate, "Accept a self-signed certificate"));
                    if s.any_certificate {
                        note(ui, "Common on a NAS at home. The connection is encrypted, but the app can't tell whether it is really your server.");
                    }
                }
                note(ui, "Does your computer show the folder already? Then you don't need this: add it like any folder. That also works for AFP and NFS version 4.");
                if let Some(i) = e.of
                    && ui.button("Remove this server…").clicked()
                {
                    remove = Some(i);
                }
            });
            s.port = e.port.trim().parse().unwrap_or(0);
            ui.add_space(4.0);
            if s.scheme == Scheme::Nfs {
                note(ui, "NFS has no password: the server goes by the computer's address and the user and group number. Only version 3 is supported.");
            } else if s.scheme.is_open() {
                callout(ui, k.warn, |ui| {
                    note(ui, "The password and file names travel unencrypted. Use this only on a network you trust.");
                });
            }
            if !s.password.is_empty() && !e.kept {
                note(ui, "The password is kept in the app's own folder on this computer, readable by your account only.");
            }
            if *s != before {
                e.result = None;
                e.key.clear();
            }
            match &e.result {
                Some(Ok(t)) => callout(ui, k.good, |ui| drop(ui.label(t))),
                Some(Err(t)) => callout(ui, k.bad, |ui| trouble(ui, t, s)),
                None => {}
            }
            if !e.key.is_empty() {
                callout(ui, k.warn, |ui| {
                    ui.label(RichText::new("Is this your server?").font(bold(14.0)));
                    note(ui, "It is the first time you connect. If you can, compare this fingerprint with the one the server shows:");
                    ui.add(egui::Label::new(RichText::new(&e.key).monospace()).wrap());
                    if ui.button("Trust it and go on").clicked() {
                        e.site.host_key = std::mem::take(&mut e.key);
                        attempt = true;
                    }
                });
            }
        });
        let double = st.sites.iter().enumerate().any(|(i, s)| Some(i) != e.of && s.base() == e.site.base());
        ui.add_space(8.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 38.0), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let ready = !e.site.host.trim().is_empty() && !e.trying && !double;
            if big(ui, "Connect", true, ready)
                .on_hover_text("Keeps the server in the list and opens it")
                .on_disabled_hover_text("Type the address first")
                .clicked()
            {
                e.save = true;
                attempt = true;
            }
            if big(ui, "Test", false, ready).on_hover_text("Tries it, and keeps nothing").clicked() {
                e.save = false;
                attempt = true;
            }
            close = big(ui, "Cancel", false, true).clicked();
            if e.trying {
                ui.spinner();
                ui.label("Connecting…");
            } else if double {
                cut(ui, RichText::new("This server and user are in the list already").color(k.warn));
            }
        });
        if attempt {
            e.trying = true;
            e.result = None;
            let s = e.site.clone();
            self.news = Some(work(ui.ctx(), move || {
                let r = witty_netfs::test(&s).map_err(|e| e.to_string());
                News::Tried(s, r)
            }));
        }
        if close {
            self.edit = None;
            // Without a server there is nothing behind the form.
            self.open = !st.sites.is_empty();
        }
        if remove.is_some() {
            self.remove = remove;
        }
    }

    fn files(&mut self, ui: &mut Ui, st: &Settings, asked: &mut Asked) {
        let k = colors(ui);
        let mut go: Option<PathBuf> = None;
        let mut change = None;
        let Some(b) = &mut self.browse else { return };
        let Some(site) = st.sites.get(b.site) else {
            self.browse = None;
            return;
        };
        let base = PathBuf::from(site.base());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let up = b.dir.parent().filter(|_| b.dir != base).map(Path::to_path_buf);
            if ui.add_enabled_ui(up.is_some(), |ui| icon_button(ui, Icon::Back, "Up a folder")).inner.clicked() {
                go = up;
            }
            // From the server to the folder shown, each to press.
            let mut parts: Vec<&Path> = b.dir.ancestors().take_while(|a| a.starts_with(&base)).collect();
            parts.reverse();
            let hidden = parts.len().saturating_sub(5);
            for (i, p) in parts.iter().enumerate().filter(|(i, _)| *i == 0 || *i > hidden) {
                let name = if i == 0 {
                    if site.name.is_empty() { site.host.clone() } else { site.name.clone() }
                } else {
                    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
                };
                if i > 0 {
                    ui.label(RichText::new(if i == hidden + 1 && hidden > 0 { "/ … /" } else { "/" }).color(k.faint));
                }
                if ui.add(egui::Button::new(RichText::new(name).size(14.0)).frame(false)).clicked() {
                    go = Some(p.to_path_buf());
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Gear, "Change this server").clicked() {
                    change = Some(b.site);
                }
                ui.add(edit(&mut b.find).hint_text("Find here").desired_width(110.0));
            });
        });
        let picked = b.rows.as_ref().map_or(0, |r| r.iter().filter(|r| r.on).count());
        let foot = 50.0;
        ui.add_space(6.0);
        match &mut b.rows {
            _ if b.busy => {
                ui.allocate_ui(vec2(ui.available_width(), ui.available_height() - foot), |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Reading the folder…");
                    });
                    ui.allocate_space(ui.available_size());
                });
            }
            Err(e) => {
                ui.allocate_ui(vec2(ui.available_width(), ui.available_height() - foot), |ui| {
                    callout(ui, k.bad, |ui| {
                        trouble(ui, e, site);
                        if ui.button("Try again").clicked() {
                            go = Some(b.dir.clone());
                        }
                    });
                    ui.allocate_space(ui.available_size());
                });
            }
            Ok(rows) => {
                let words = b.find.trim().to_lowercase();
                let view: Vec<usize> = (0..rows.len())
                    .filter(|i| words.is_empty() || rows[*i].name.to_lowercase().contains(&words))
                    .collect();
                ui.spacing_mut().item_spacing.y = 0.0;
                ScrollArea::vertical()
                    .id_salt("files")
                    .max_height(ui.available_height() - foot)
                    .auto_shrink([false, false])
                    .show_rows(ui, 30.0, view.len(), |ui, range| {
                        for i in range {
                            let row = &mut rows[view[i]];
                            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                            resp.widget_info(|| {
                                egui::WidgetInfo::selected(egui::Role::ListItem, true, row.on, &row.name)
                            });
                            if row.on || resp.hovered() || resp.has_focus() {
                                ui.painter().rect_filled(
                                    r,
                                    4.0,
                                    if row.on { k.accent.gamma_multiply(0.2) } else { k.hover },
                                );
                            }
                            let tick =
                                egui::Rect::from_center_size(r.left_center() + vec2(13.0, 0.0), vec2(14.0, 14.0));
                            let hit = ui.interact(tick.expand(5.0), resp.id.with("tick"), Sense::click());
                            icon(ui.painter(), tick, Icon::Tick(row.on), if row.on { k.accent } else { k.faint });
                            let pic = egui::Rect::from_center_size(r.left_center() + vec2(34.0, 0.0), vec2(13.0, 13.0));
                            if row.dir {
                                ui.painter().rect_filled(pic.shrink2(vec2(0.0, 2.0)), 2.0, k.accent_text);
                            } else {
                                icon(ui.painter(), pic, Icon::Play, k.faint);
                            }
                            let p = ui.painter().with_clip_rect(r.with_max_x(r.right() - 80.0));
                            p.text(
                                r.left_center() + vec2(48.0, 0.0),
                                egui::Align2::LEFT_CENTER,
                                &row.name,
                                font(13.0),
                                k.text,
                            );
                            if !row.dir {
                                ui.painter().text(
                                    r.right_center() - vec2(8.0, 0.0),
                                    egui::Align2::RIGHT_CENTER,
                                    size(row.len),
                                    font(12.0),
                                    k.faint,
                                );
                            }
                            if hit.clicked() || (resp.clicked() && !row.dir) {
                                row.on = !row.on;
                            } else if resp.clicked() {
                                go = Some(row.path.clone());
                            }
                        }
                    });
                if view.is_empty() && !b.busy {
                    ui.label(
                        RichText::new(if words.is_empty() {
                            "This folder is empty"
                        } else {
                            "Nothing with those words"
                        })
                        .color(k.faint),
                    );
                }
            }
        }
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (text, on) = match picked {
                    0 => (
                        "Add this whole folder".to_owned(),
                        b.dir != base || !matches!(site.scheme, Scheme::Smb | Scheme::Nfs),
                    ),
                    1 => ("Add 1 item".to_owned(), true),
                    n => (format!("Add {n} items"), true),
                };
                let on = on && !b.busy && b.rows.is_ok();
                if big(ui, &text, true, on).clicked()
                    || (on && picked > 0 && ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter)))
                {
                    asked.add = match &b.rows {
                        Ok(r) if picked > 0 => r.iter().filter(|r| r.on).map(|r| r.path.clone()).collect(),
                        _ => vec![b.dir.clone()],
                    };
                }
                cut(ui, RichText::new("Folders are searched with everything in them").size(12.0).color(k.faint));
            });
        });
        if let Some(d) = go {
            let i = b.site;
            self.go(ui.ctx(), i, d);
        }
        if let Some(i) = change {
            self.change(i, &st.sites[i].clone());
        }
    }

    fn confirm(&mut self, ctx: &egui::Context, st: &mut Settings, asked: &mut Asked) {
        let Some(i) = self.remove else { return };
        let Some(s) = st.sites.get(i) else {
            self.remove = None;
            return;
        };
        let name = if s.name.is_empty() { s.host.clone() } else { s.name.clone() };
        let mut done = false;
        let m = egui::Modal::new(egui::Id::unique("network-remove")).frame(Frame::popup(&ctx.global_style()).corner_radius(14).inner_margin(20)).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(RichText::new(format!("Remove {name}?")).font(bold(18.0)));
            note(ui, "Its address and password are forgotten here. Nothing on the server changes. Renames made there can't be put back until you add it again.");
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if big(ui, "Remove", true, true).clicked() {
                    st.sites.remove(i);
                    witty_netfs::set_sites(st.sites.clone());
                    self.browse = None;
                    self.edit = None;
                    asked.changed = true;
                    done = true;
                }
                done |= big(ui, "Keep", false, true).clicked();
            });
        });
        if done || m.should_close() {
            self.remove = None;
        }
    }
}

fn note_big(ui: &mut Ui, text: &str) {
    let c = colors(ui).dim;
    ui.add(egui::Label::new(RichText::new(text).size(14.0).color(c)).wrap());
}

/// Which servers are of this kind.
fn about(s: Scheme) -> &'static str {
    match s {
        Scheme::Smb => "Windows shares and most NAS. Versions 2 and 3",
        Scheme::Nfs => "Version 3. For Linux and some NAS",
        Scheme::Sftp => "Any server with SSH. With a password or a key file",
        Scheme::Ftp => "Old, and nothing is encrypted",
        Scheme::Ftps => "FTP, encrypted",
        Scheme::Dav => "Without encryption",
        Scheme::Davs => "Encrypted. Common for storage online",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    #[test]
    fn a_pasted_address_is_taken_apart() {
        let of = |t: &str| {
            let (mut s, mut port) = (Site { host: t.into(), ..Site::default() }, String::new());
            address(&mut s, &mut port);
            (s.scheme, s.host, s.path, s.user, s.password, port)
        };
        let s = String::from;
        assert_eq!(of("nas.local"), (Scheme::Smb, s("nas.local"), s(""), s(""), s(""), s("")));
        assert_eq!(of(r"\\nas\Videos\TV"), (Scheme::Smb, s("nas"), s("Videos/TV"), s(""), s(""), s("")));
        assert_eq!(
            of("sftp://kim:pw@box:2222/media"),
            (Scheme::Sftp, s("box"), s("media"), s("kim"), s("pw"), s("2222"))
        );
    }

    fn picture(h: &mut Harness<'_, (Network, Settings)>, name: &str) {
        if let Some(d) = std::env::var_os("WMR_SHOTS") {
            h.render().expect("drawn").save(std::path::Path::new(&d).join(format!("{name}.png"))).unwrap();
        }
    }

    fn window(
        x: f32,
        y: f32,
        light: bool,
        sites: Vec<Site>,
        edit: Option<Edit>,
    ) -> Harness<'static, (Network, Settings)> {
        let mut set = false;
        let mut h = Harness::builder().with_size(vec2(x, y)).build_ui_state(
            move |ui, (n, st): &mut (Network, Settings)| {
                if !std::mem::replace(&mut set, true) {
                    wmr_ui::theme::setup(ui.ctx());
                    ui.ctx().set_theme(if light { egui::Theme::Light } else { egui::Theme::Dark });
                }
                n.show(ui.ctx(), st);
            },
            (Network { open: true, edit, ..Network::default() }, Settings { sites, ..Settings::default() }),
        );
        (0..4).for_each(|_| h.step());
        h
    }

    /// What was kept is never shown, nor what a server says when it repeats it.
    #[test]
    fn a_password_is_never_shown() {
        let site = Site {
            name: "Attic".into(),
            host: "nas.local".into(),
            user: "kim".into(),
            password: "tr0ub4dor".into(),
            ..Site::default()
        };
        let mut h = window(1240.0, 760.0, false, vec![site.clone()], None);
        h.state_mut().0.change(0, &site);
        let why = "The server refused: bad login kim tr0ub4dor".to_owned();
        h.state_mut().0.edit.as_mut().unwrap().result = Some(Err(why));
        (0..3).for_each(|_| h.step());
        picture(&mut h, "net-change");
        assert!(h.query_by_label("That didn't work").is_some() && h.query_by_label("Show").is_none());
        assert!(h.query_by_label_contains("tr0ub4dor").is_none() && h.query_by_value("tr0ub4dor").is_none());
        // Saving something else keeps it.
        assert_eq!(h.state().0.edit.as_ref().unwrap().site.password, "tr0ub4dor");
    }

    #[test]
    fn the_first_server() {
        for (x, y, light, tag) in
            [(1280.0, 800.0, false, "dark"), (1280.0, 800.0, true, "light"), (900.0, 560.0, false, "small")]
        {
            let mut h = window(x, y, light, Vec::new(), None);
            picture(&mut h, &format!("net-first-{tag}"));
            assert!(h.query_by_label("Domain").is_none());
            h.get_by_label("More").click();
            (0..4).for_each(|_| h.step());
            picture(&mut h, &format!("net-more-{tag}"));
            let e = h.state_mut().0.edit.as_mut().unwrap();
            (e.more, e.site.host) = (false, "nas.local".into());
            e.result = Some(Err("The server can't be reached (timed out)".into()));
            (0..4).for_each(|_| h.step());
            assert!(h.query_by_label("The server doesn't answer").is_some());
            picture(&mut h, &format!("net-error-{tag}"));
            let r = h.get_by_label("Connect").rect();
            assert!(r.bottom() < y, "{tag}: {r:?}");
        }
    }

    #[test]
    fn folders_of_a_server() {
        let sites = ["Attic", "Office"]
            .map(|n| Site { name: n.into(), host: format!("{}.local", n.to_lowercase()), ..Site::default() })
            .to_vec();
        for (x, y, light, tag) in [(1280.0, 800.0, false, "dark"), (900.0, 560.0, true, "small")] {
            let mut h = window(x, y, light, sites.clone(), None);
            picture(&mut h, &format!("net-choose-{tag}"));
            let dir = PathBuf::from(format!("{}/Videos", sites[0].base()));
            let row =
                |n: &str, d: bool, on: bool| Row { path: dir.join(n), name: n.into(), dir: d, len: 734_000_000, on };
            let rows = vec![
                row("Harbour Lights", true, true),
                row("Old films", true, false),
                row("Night Ferry (1987).avi", false, false),
            ];
            h.state_mut().0.browse =
                Some(Browse { site: 0, dir: dir.clone(), rows: Ok(rows), busy: false, find: String::new() });
            (0..3).for_each(|_| h.step());
            picture(&mut h, &format!("net-files-{tag}"));
            assert!(h.get_by_label("Add 1 item").rect().bottom() < y);
        }
    }
}
