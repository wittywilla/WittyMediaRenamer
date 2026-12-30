//! Servers: adding them, trying them, and choosing folders and files on them.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, Align, Key, Layout, RichText, ScrollArea, Sense, Ui, vec2};
use witty_netfs::{Scheme, Site, disk};
use wmr_core::settings::Settings;
use wmr_ui::theme::{Icon, bold, colors, font, icon};
use wmr_ui::widgets::{edit, named, callout, cut, field, icon_button, icon_text, note, primary, secret};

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

impl Network {
    /// Shows the window while `open`.
    pub fn show(&mut self, ctx: &egui::Context, st: &mut Settings) -> Asked {
        let mut asked = Asked::default();
        self.listen(ctx, st, &mut asked);
        if !self.open {
            return asked;
        }
        let area = ctx.content_rect().size();
        let m = egui::Modal::new(egui::Id::unique("network")).show(ctx, |ui| {
            ui.set_width((area.x - 80.0).clamp(480.0, 860.0));
            let much = self.edit.is_some() || self.browse.is_some() || st.sites.len() > 5;
            ui.set_height(if much { (area.y - 80.0).clamp(320.0, 560.0) } else { 250.0 });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Network").font(bold(15.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, Icon::Cross, "Close").clicked() {
                        self.open = false;
                    }
                });
            });
            ui.separator();
            let h = ui.available_height();
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(200.0, h), Layout::top_down_justified(Align::Min), |ui| {
                    ui.set_width(200.0);
                    self.servers(ui, st);
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_height(h);
                    if self.edit.is_some() {
                        self.form(ui, st, &mut asked);
                    } else if self.browse.is_some() {
                        self.files(ui, st, &mut asked);
                    } else {
                        welcome(ui);
                    }
                });
            });
        });
        wmr_ui::tour::put(ctx, "network", m.response.rect);
        // Escape in a form goes back to the list, not out of the window with what was typed.
        if m.should_close() && self.edit.is_none() {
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
        ScrollArea::vertical().max_height(ui.available_height() - 34.0).auto_shrink([false, true]).show(ui, |ui| {
            for (i, s) in st.sites.iter().enumerate() {
                let on = self.edit.is_none() && self.browse.as_ref().is_some_and(|b| b.site == i);
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                let name = if s.name.is_empty() { &s.host } else { &s.name };
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
                if on || resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(r, 5.0, if on { k.raised } else { k.hover });
                }
                let p = ui.painter().with_clip_rect(r.shrink2(vec2(6.0, 0.0)));
                let at = r.left_top() + vec2(8.0, 5.0);
                p.text(at, egui::Align2::LEFT_TOP, name, font(13.0), k.text);
                let below = format!("{} · {}", s.scheme.key().to_uppercase(), s.host);
                p.text(at + vec2(0.0, 15.0), egui::Align2::LEFT_TOP, below, font(12.0), k.faint);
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
        if icon_text(ui, Icon::Folder, "Add a server").clicked() {
            self.edit = Some(Edit::default());
        }
    }

    fn change(&mut self, i: usize, s: &Site) {
        self.edit = Some(Edit {
            of: Some(i),
            site: s.clone(),
            port: if s.port == 0 { String::new() } else { s.port.to_string() },
            ids: (s.uid.to_string(), s.gid.to_string()),
            ..Edit::default()
        });
    }

    fn form(&mut self, ui: &mut Ui, st: &Settings, _: &mut Asked) {
        let k = colors(ui);
        let mut close = false;
        let mut attempt = false;
        let Some(e) = &mut self.edit else { return };
        let before = e.site.clone();
        let wide = (ui.available_width() - 170.0).clamp(160.0, 330.0);
        ScrollArea::vertical().max_height(ui.available_height() - 36.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.label(RichText::new(if e.of.is_some() { "Change a server" } else { "Add a server" }).font(bold(13.0)));
            let s = &mut e.site;
            field(ui, "Kind", |ui| {
                let r = egui::ComboBox::from_id_salt("scheme").width(wide).selected_text(s.scheme.label()).show_ui(ui, |ui| {
                    for x in Scheme::ALL {
                        ui.selectable_value(&mut s.scheme, x, x.label());
                    }
                });
                named(&r.response, "Kind of server");
            });
            let line = |ui: &mut Ui, name: &str, v: &mut String, hint: &str| {
                field(ui, name, |ui| ui.add(edit(v).hint_text(hint).desired_width(wide)));
            };
            line(ui, "Server", &mut s.host, "nas.local or 192.168.1.20");
            let (what, hint) = match s.scheme {
                Scheme::Smb => ("Share and folder", "empty to list the shares"),
                Scheme::Nfs => ("Export and folder", "empty to list the exports"),
                _ => ("Folder", "empty for the top"),
            };
            line(ui, what, &mut s.path, hint);
            line(ui, "Name in this list", &mut s.name, "optional");
            if s.scheme == Scheme::Nfs {
                field(ui, "User and group number", |ui| {
                    ui.add(edit(&mut e.ids.0).desired_width(60.0));
                    ui.add(edit(&mut e.ids.1).desired_width(60.0));
                });
                s.uid = e.ids.0.trim().parse().unwrap_or(0);
                s.gid = e.ids.1.trim().parse().unwrap_or(0);
                note(ui, "NFS has no password: the server goes by the computer's address and these numbers. Only version 3 is supported.");
            } else {
                line(ui, "User name", &mut s.user, "");
                let pass = if s.key_file.trim().is_empty() { "Password" } else { "Key's passphrase" };
                field(ui, pass, |ui| secret(ui, "site-password", &mut s.password, "", wide));
            }
            if s.scheme == Scheme::Sftp {
                field(ui, "Key file", |ui| {
                    ui.add(edit(&mut s.key_file).hint_text("optional").desired_width(wide - 66.0));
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
                ui.add(edit(&mut e.port).hint_text(usual).desired_width(60.0));
            });
            s.port = e.port.trim().parse().unwrap_or(0);
            if matches!(s.scheme, Scheme::Ftps | Scheme::Davs) {
                field(ui, "Certificate", |ui| wmr_ui::widgets::check(ui, &mut s.any_certificate, "Accept a self-signed certificate"));
                if s.any_certificate {
                    note(ui, "Common on a NAS at home. The connection is encrypted, but the app can't tell whether it is really your server.");
                }
            }
            if s.scheme.is_open() && s.scheme != Scheme::Nfs {
                callout(ui, k.warn, |ui| {
                    note(ui, "The password and file names travel unencrypted. Use this only on a network you trust.");
                });
            }
            if !s.password.is_empty() {
                note(ui, "The password is kept in the app's own folder on this computer, readable by your account only.");
            }
            if *s != before {
                e.result = None;
                e.key.clear();
            }
            ui.add_space(4.0);
            match &e.result {
                Some(Ok(t)) => callout(ui, k.good, |ui| drop(note(ui, t))),
                Some(Err(t)) => callout(ui, k.bad, |ui| drop(note(ui, t))),
                None => {}
            }
            if !e.key.is_empty() {
                callout(ui, k.warn, |ui| {
                    ui.label("Is this your server?");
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
        ui.with_layout(Layout::right_to_left(Align::Max), |ui| {
            let ready = !e.site.host.trim().is_empty() && !e.trying && !double;
            if primary(ui, "Save and open", ready).clicked() {
                e.save = true;
                attempt = true;
            }
            if ui.add_enabled(ready, egui::Button::new("Test").min_size(vec2(0.0, 26.0))).clicked() {
                e.save = false;
                attempt = true;
            }
            if ui.add(egui::Button::new("Cancel").min_size(vec2(0.0, 26.0))).clicked() {
                close = true;
            }
            if e.trying {
                ui.spinner();
                ui.label("Connecting…");
            } else if double {
                ui.label(RichText::new("This server and user are in the list already").color(k.warn));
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
                if ui.add(egui::Button::new(RichText::new(name).size(12.0)).frame(false)).clicked() {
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
        let foot = 34.0;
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
                        ui.label("This folder can't be read");
                        note(ui, e);
                        if ui.button("Try again").clicked() {
                            go = Some(b.dir.clone());
                        }
                    });
                    ui.allocate_space(ui.available_size());
                });
            }
            Ok(rows) => {
                let words = b.find.trim().to_lowercase();
                let view: Vec<usize> =
                    (0..rows.len()).filter(|i| words.is_empty() || rows[*i].name.to_lowercase().contains(&words)).collect();
                ui.spacing_mut().item_spacing.y = 0.0;
                ScrollArea::vertical().max_height(ui.available_height() - foot).auto_shrink([false, false]).show_rows(
                    ui,
                    23.0,
                    view.len(),
                    |ui, range| {
                        for i in range {
                            let row = &mut rows[view[i]];
                            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 23.0), Sense::click());
                            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, row.on, &row.name));
                            if row.on || resp.hovered() || resp.has_focus() {
                                ui.painter().rect_filled(r, 4.0, if row.on { k.accent.gamma_multiply(0.2) } else { k.hover });
                            }
                            let tick = egui::Rect::from_center_size(r.left_center() + vec2(13.0, 0.0), vec2(14.0, 14.0));
                            let hit = ui.interact(tick.expand(5.0), resp.id.with("tick"), Sense::click());
                            icon(ui.painter(), tick, Icon::Tick(row.on), if row.on { k.accent } else { k.faint });
                            let pic = egui::Rect::from_center_size(r.left_center() + vec2(34.0, 0.0), vec2(13.0, 13.0));
                            if row.dir {
                                ui.painter().rect_filled(pic.shrink2(vec2(0.0, 2.0)), 2.0, k.accent_text);
                            } else {
                                icon(ui.painter(), pic, Icon::Play, k.faint);
                            }
                            let p = ui.painter().with_clip_rect(r.with_max_x(r.right() - 80.0));
                            p.text(r.left_center() + vec2(48.0, 0.0), egui::Align2::LEFT_CENTER, &row.name, font(13.0), k.text);
                            if !row.dir {
                                ui.painter().text(r.right_center() - vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER, size(row.len), font(12.0), k.faint);
                            }
                            if hit.clicked() || (resp.clicked() && !row.dir) {
                                row.on = !row.on;
                            } else if resp.clicked() {
                                go = Some(row.path.clone());
                            }
                        }
                    },
                );
                if view.is_empty() && !b.busy {
                    ui.label(RichText::new(if words.is_empty() { "This folder is empty" } else { "Nothing with those words" }).color(k.faint));
                }
            }
        }
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (text, on) = match picked {
                    0 => ("Add this whole folder".to_owned(), b.dir != base || !matches!(site.scheme, Scheme::Smb | Scheme::Nfs)),
                    1 => ("Add 1 item".to_owned(), true),
                    n => (format!("Add {n} items"), true),
                };
                let on = on && !b.busy && b.rows.is_ok();
                if primary(ui, &text, on).clicked() || (on && picked > 0 && ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter))) {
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
        let m = egui::Modal::new(egui::Id::unique("network-remove")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.label(RichText::new(format!("Remove {name}?")).font(bold(14.0)));
            note(ui, "Its address and password are forgotten here. Nothing on the server changes. Renames made there can't be put back until you add it again.");
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if primary(ui, "Remove", true).clicked() {
                    st.sites.remove(i);
                    witty_netfs::set_sites(st.sites.clone());
                    self.browse = None;
                    self.edit = None;
                    asked.changed = true;
                    done = true;
                }
                done |= ui.button("Keep").clicked();
            });
        });
        if done || m.should_close() {
            self.remove = None;
        }
    }
}

fn welcome(ui: &mut Ui) {
    ui.label(RichText::new("Files on other computers").font(bold(13.0)));
    note(ui, "Add a NAS, a Windows share or a server to rename files where they are. Nothing needs to be mounted first.");
    ui.add_space(4.0);
    for (a, b) in [
        ("SMB", "Windows shares and most NAS. Versions 2 and 3."),
        ("NFS", "Version 3."),
        ("SFTP", "Any server with SSH. Password or key file."),
        ("FTP", "With TLS or without."),
        ("WebDAV", "Over HTTPS or without."),
    ] {
        field(ui, a, |ui| note(ui, b));
    }
    ui.add_space(4.0);
    note(ui, "Anything else your system can mount, such as AFP or NFS version 4, works as an ordinary folder.");
}
