//! The window with every name of a title: by language, by service, and whatever else it is called.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, Align, ComboBox, Layout, RichText, ScrollArea, Ui, vec2};
use wmr_core::companies::{self, Company, Logo, ROLES};
use wmr_core::job::{self, Item};
use wmr_core::metadata::Mode;
use wmr_core::titles::{self, Names, Other, SERVICES, Service, Title};
use wmr_ui::theme::{Icon, bold, colors};
use wmr_ui::widgets::{edit, icon_button, named, note, primary};

use crate::app::App;
use crate::work::{Id, Lane};

pub struct NamesWindow {
    id: Id,
    series: bool,
    names: Names,
    /// An episode's own title in other languages.
    episode: Vec<Title>,
    /// What lies beside the file has been read.
    pub ready: bool,
    was: (Names, Vec<Title>),
    /// What is typed for each service.
    typed: Vec<String>,
    logos: Logos,
}

/// Logos to look at. They are fetched and opened apart, one after the other.
#[derive(Default)]
pub struct Logos {
    seen: Vec<(Logo, Result<Option<egui::TextureHandle>, String>)>,
    come: Option<Receiver<(Logo, Result<egui::ColorImage, String>)>>,
}

const CHIP: egui::Vec2 = vec2(72.0, 24.0);

/// Small, on a ground it can be seen on: many are all black or all white, and see-through.
fn small(data: &[u8]) -> Result<egui::ColorImage, String> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut most = image::Limits::default();
    (most.max_image_width, most.max_image_height, most.max_alloc) = (Some(8000), Some(8000), Some(256 << 20));
    r.limits(most);
    let (w, h) = (CHIP.x as u32 * 2, CHIP.y as u32 * 2);
    let i = r.decode().map_err(|e| e.to_string())?.thumbnail(w - 12, h - 8).to_rgba8();
    let (sum, all) = i.pixels().fold((0.0, 0.0), |(s, n), p| {
        let a = f32::from(p[3]);
        (s + (f32::from(p[0]) * 0.3 + f32::from(p[1]) * 0.59 + f32::from(p[2]) * 0.11) * a, n + a)
    });
    let ground = if all > 0.0 && sum / all > 150.0 { [38, 40, 46, 255] } else { [246, 246, 248, 255] };
    let mut out = image::RgbaImage::from_pixel(w, h, image::Rgba(ground));
    image::imageops::overlay(&mut out, &i, i64::from((w - i.width()) / 2), i64::from((h - i.height()) / 2));
    Ok(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], out.as_raw()))
}

impl Logos {
    /// Asks for those that weren't yet. `of` is the file they may lie beside.
    pub fn want(&mut self, ctx: &egui::Context, list: &[Company], of: &Arc<Item>) {
        let done: Vec<_> = self.come.iter().flat_map(|c| c.try_iter()).collect();
        for (l, r) in done {
            let r = r.map(|i| Some(ctx.load_texture("company", i, egui::TextureOptions::LINEAR)));
            if let Some(x) = self.seen.iter_mut().find(|x| x.0 == l) {
                x.1 = r;
            }
        }
        if self.seen.iter().any(|x| matches!(x.1, Ok(None))) {
            return;
        }
        let mut new: Vec<Logo> = Vec::new();
        for c in list {
            if c.logo != Logo::None && !new.contains(&c.logo) && !self.seen.iter().any(|x| x.0 == c.logo) {
                new.push(c.logo.clone());
            }
        }
        if new.is_empty() {
            return;
        }
        self.seen.extend(new.iter().map(|l| (l.clone(), Ok(None))));
        let (tell, told) = channel();
        self.come = Some(told);
        let (ctx, of) = (ctx.clone(), of.clone());
        std::thread::spawn(move || {
            let inside = new.iter().any(|l| matches!(l, Logo::Inside(_)));
            let file = inside.then(|| wmr_core::metadata::witty_beside(&of.path, &of.info)).flatten();
            for l in new {
                let r = companies::picture(&l, file.as_ref()).and_then(|b| small(&b));
                // The window was closed.
                if tell.send((l, r)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
    }

    /// Whether this one couldn't be had, so that a name can stand in its place.
    pub fn failed(&self, l: &Logo) -> bool {
        self.seen.iter().any(|x| x.0 == *l && x.1.is_err())
    }

    pub fn show(&self, ui: &mut Ui, c: &Company) {
        let k = colors(ui);
        let (r, resp) = ui.allocate_exact_size(CHIP, egui::Sense::hover());
        let state = self.seen.iter().find(|x| x.0 == c.logo).map(|x| &x.1);
        let say = |t: &str| {
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(11.0), k.dim);
        };
        let tip = match state {
            None => {
                say("No logo");
                "No logo is known".to_owned()
            }
            Some(Ok(None)) => {
                say("…");
                "The logo is on its way".into()
            }
            Some(Ok(Some(t))) => {
                egui::Image::new(t).corner_radius(3.0).paint_at(ui, r);
                format!("The logo of {}", c.name)
            }
            Some(Err(e)) => {
                say("Not shown");
                format!("The logo can't be shown: {e}")
            }
        };
        named(&resp, &tip);
        resp.on_hover_text(tip);
    }
}

/// Networks, studios, labels: what each did, its logo and its name.
fn company_rows(ui: &mut Ui, list: &mut Vec<Company>, logos: &Logos) {
    let mut gone = None;
    for (n, c) in list.iter_mut().enumerate() {
        ui.push_id(("company", n), |ui| {
            ui.horizontal(|ui| {
                let label = format!("{} {}", companies::role_name(&c.role), n + 1);
                let r = ComboBox::from_id_salt("role").width(LEFT - 8.0).selected_text(companies::role_name(&c.role)).show_ui(ui, |ui| {
                    for (k, t) in ROLES {
                        ui.selectable_value(&mut c.role, (*k).to_owned(), *t);
                    }
                });
                named(&r.response, &format!("What {label} did"));
                logos.show(ui, c);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, Icon::Cross, &format!("Remove {label}")).clicked() {
                        gone = Some(n);
                    }
                    let r = ui.menu_button("Logo", |ui| {
                        if ui.button("Choose a picture…").clicked() {
                            ui.close();
                            if let Some(p) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                                c.logo = Logo::File(p);
                            }
                        }
                        ui.menu_button("From Wikimedia Commons", |ui| {
                            ui.set_max_width(330.0);
                            wmr_ui::widgets::notice(ui, "Copyright and trademarks", companies::RIGHTS);
                            let find: String = format!("{} logo", c.name).chars().map(|c| if c.is_alphanumeric() { c } else { '+' }).collect();
                            note(ui, "1. Find the logo there and open its page.");
                            ui.hyperlink_to("Search Wikimedia Commons", format!("https://commons.wikimedia.org/w/index.php?ns6=1&search={find}"));
                            note(ui, "2. Copy that page's address and paste it here.");
                            let id = ui.scope_id().with("commons");
                            let mut t = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
                            let r = ui.add(edit(&mut t).hint_text("https://commons.wikimedia.org/wiki/File:…").desired_width(310.0));
                            named(&r, "Address of the logo's page");
                            let hit = companies::commons_logo(&t);
                            if !t.trim().is_empty() && hit.is_none() {
                                note(ui, "This isn't the page of a picture there. Its address has \"File:\" in it.");
                            }
                            if ui.add_enabled(hit.is_some(), egui::Button::new("Use this logo")).clicked() {
                                c.logo = hit.unwrap_or_default();
                                t.clear();
                                ui.close();
                            }
                            ui.data_mut(|d| d.insert_temp(id, t));
                        });
                        if ui.add_enabled(c.logo != Logo::None, egui::Button::new("No logo")).clicked() {
                            c.logo = Logo::None;
                            ui.close();
                        }
                    });
                    named(&r.response, &format!("Logo of {label}"));
                    let r = ui.add(edit(&mut c.name).desired_width(ui.available_width()).char_limit(200));
                    named(&r, &format!("Name of {label}"));
                });
            });
        });
    }
    gone.map(|n| list.remove(n));
    let r = ComboBox::from_id_salt("company").width(LEFT - 8.0).selected_text("Add one").show_ui(ui, |ui| {
        for (k, t) in ROLES {
            if ui.selectable_label(false, *t).clicked() {
                list.push(Company { role: (*k).into(), ..Company::default() });
            }
        }
    });
    named(&r.response, "Add a network, studio or label");
}

const LEFT: f32 = 150.0;

/// A line: what it is, the name, and what can be done with it. True for `Use`, and whether it is to go.
fn row(ui: &mut Ui, label: &str, tip: &str, text: &mut String, can_use: bool) -> (bool, bool) {
    let k = colors(ui);
    let (mut take, mut gone) = (false, false);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(LEFT, 24.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(LEFT);
            let r = ui.add(egui::Label::new(RichText::new(label).color(k.dim)).truncate());
            if !tip.is_empty() {
                r.on_hover_text(tip);
            }
        });
        ends(ui, label, text, can_use, &mut take, &mut gone);
    });
    (take, gone)
}

fn ends(ui: &mut Ui, label: &str, text: &mut String, can_use: bool, take: &mut bool, gone: &mut bool) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        *gone = icon_button(ui, Icon::Cross, &format!("Remove {label}")).clicked();
        if can_use {
            let r = ui.add_enabled(!text.trim().is_empty(), egui::Button::new("Use")).on_hover_text("Make this the title");
            named(&r, &format!("Use {label}"));
            *take = r.clicked();
        }
        let r = ui.add(edit(text).desired_width(ui.available_width()).char_limit(200));
        named(&r, &format!("Name, {label}"));
    });
}

fn languages(ui: &mut Ui, id: &str, list: &mut Vec<Title>, can_use: bool) -> Option<String> {
    let mut out = None;
    let mut gone = None;
    for (n, t) in list.iter_mut().enumerate() {
        let (a, b) = ui.push_id((id, n), |ui| row(ui, &titles::name(&t.lang), &t.lang, &mut t.text, can_use)).inner;
        if a {
            out = Some(t.text.clone());
        }
        if b {
            gone = Some(n);
        }
    }
    gone.map(|n| list.remove(n));
    let r = ComboBox::from_id_salt(id).width(LEFT - 8.0).height(300.0).selected_text("Add a language").show_ui(ui, |ui| {
        let all = wmr_core::lang::all().map(|(c, n)| (c.to_owned(), n));
        let more = ["ja-Latn", "ko-Latn", "zh-Hans", "zh-Hant", "en-GB", "pt-BR", "es-MX", "fr-CA"].map(|c| (c.to_owned(), titles::name(c)));
        for (c, n) in all.chain(more) {
            if !list.iter().any(|t| t.lang == c) && ui.selectable_label(false, n).clicked() {
                list.push(Title { lang: c, ..Title::default() });
            }
        }
    });
    named(&r.response, if id == "episode" { "Add a language for the episode" } else { "Add a language" });
    out
}

fn head(ui: &mut Ui, s: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(s).font(bold(12.5)));
}

impl App {
    /// How many names the selected file has, for its button.
    pub fn count_names(it: &Item) -> usize {
        let n = it.names.as_deref().or(it.found.as_ref().map(|f| &*f.names));
        n.map_or(0, |n| n.titles.len() + n.services.len() + n.others.len())
    }

    pub fn open_names(&mut self, i: usize) {
        let r = &self.rows[i];
        let it = &r.item;
        let names = it.names.as_deref().or(it.found.as_ref().map(|f| &*f.names)).cloned().unwrap_or_default();
        let known = it.found.as_ref().zip(it.ep.as_ref()).and_then(|(f, e)| f.episode_titles.get(&e.id));
        let episode = it.titles.clone().or(known.cloned()).unwrap_or_default();
        let w = NamesWindow { id: r.id, series: it.info.kind.is_series(), was: (names.clone(), episode.clone()), names, episode, ready: false, typed: Vec::new(), logos: Logos::default() };
        // Once a person changed them here, the file's own are in there already.
        let read = it.names.is_none() && it.titles.is_none();
        self.names = Some(NamesWindow { ready: !read, ..w });
        if read {
            self.work.read_names(r.id, r.item.clone());
        }
    }

    /// What the witty files beside it hold comes first: a person may have written it.
    pub fn names_read(&mut self, id: Id, there: (Option<Names>, Option<Names>)) {
        let Some(w) = self.names.as_mut().filter(|w| w.id == id && !w.ready) else { return };
        if let Some(n) = there.0 {
            w.names = titles::join(n, &w.names);
        }
        if let Some(n) = there.1 {
            let known = Names { titles: std::mem::take(&mut w.episode), ..Names::default() };
            w.episode = titles::join(n, &known).titles;
        }
        w.was = (w.names.clone(), w.episode.clone());
        w.typed.clear();
        w.ready = true;
    }

    pub fn names_window(&mut self, ctx: &egui::Context) {
        let Some(w) = &mut self.names else { return };
        let Some(i) = self.rows.iter().position(|r| r.id == w.id) else {
            self.names = None;
            return;
        };
        let (mut take, mut name, mut keep, mut save, mut close) = (None, None, false, false, false);
        let title = self.rows[i].item.info.title.clone();
        let busy = !w.ready;
        if !busy {
            w.logos.want(ctx, &w.names.companies, &self.rows[i].item);
        }
        let m = egui::Modal::new(egui::Id::unique("names")).show(ctx, |ui| {
            let k = colors(ui);
            ui.set_width(600.0);
            ui.label(RichText::new("Names").font(bold(14.0)));
            ui.colored_label(k.dim, if w.series { format!("{title}: for all its episodes") } else { title });
            let h = (ctx.content_rect().height() - 190.0).clamp(160.0, 520.0);
            ui.add_enabled_ui(!busy, |ui| {
                ScrollArea::vertical().max_height(h).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    head(ui, "What each service calls it");
                    let mut gone = None;
                    if w.typed.len() != w.names.services.len() {
                        w.typed = w.names.services.iter().map(|x| x.shown().to_owned()).collect();
                    }
                    let mut used = None;
                    for (n, (x, typed)) in w.names.services.iter_mut().zip(&mut w.typed).enumerate() {
                        let mut tip = if x.original.is_empty() { String::new() } else { format!("Original title there: {}", x.original) };
                        if !x.id.is_empty() {
                            tip += &format!("{}Its number there: {}", if tip.is_empty() { "" } else { "\n" }, x.id);
                        }
                        let (a, b) = ui.push_id(("service", n), |ui| row(ui, titles::service_name(&x.source), &tip, typed, true)).inner;
                        if !busy {
                            x.correct(typed);
                        }
                        if !x.correction.is_empty() && !x.title.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(LEFT + 8.0);
                                note(ui, &format!("{} says “{}”. Yours is used.", titles::service_name(&x.source), x.title));
                            });
                        }
                        if a {
                            take = Some(x.shown().to_owned());
                            used = Some(n);
                        }
                        if b {
                            gone = Some(n);
                        }
                    }
                    if let Some(n) = used {
                        w.names.services.iter_mut().enumerate().for_each(|(i, x)| x.chosen = i == n);
                    }
                    if let Some(n) = gone {
                        w.names.services.remove(n);
                        w.typed.remove(n);
                    }
                    let r = ComboBox::from_id_salt("service").width(LEFT - 8.0).selected_text("Add a service").show_ui(ui, |ui| {
                        for (key, label) in SERVICES {
                            if !w.names.services.iter().any(|x| x.source == *key) && ui.selectable_label(false, *label).clicked() {
                                w.names.services.push(Service { source: (*key).into(), ..Service::default() });
                            }
                        }
                    });
                    named(&r.response, "Add a service");

                    head(ui, "In other languages");
                    if let Some(t) = languages(ui, "languages", &mut w.names.titles, true) {
                        take = Some(t);
                    }
                    if w.series {
                        head(ui, "This episode's title in other languages");
                        name = languages(ui, "episode", &mut w.episode, true);
                    }

                    head(ui, "Networks, studios and labels");
                    company_rows(ui, &mut w.names.companies, &w.logos);

                    head(ui, "Other names");
                    let mut gone = None;
                    for (n, x) in w.names.others.iter_mut().enumerate() {
                        ui.push_id(("other", n), |ui| {
                            ui.horizontal(|ui| {
                                let hint = if x.lang.is_empty() { "What or where".to_owned() } else { titles::name(&x.lang) };
                                let r = ui.add_sized(vec2(LEFT, 24.0), edit(&mut x.note).hint_text(hint).char_limit(100));
                                named(&r, &format!("What other name {} is", n + 1));
                                let (mut a, mut b) = (false, false);
                                ends(ui, &format!("other name {}", n + 1), &mut x.title, true, &mut a, &mut b);
                                if a {
                                    take = Some(x.title.clone());
                                }
                                if b {
                                    gone = Some(n);
                                }
                            });
                        });
                    }
                    gone.map(|n| w.names.others.remove(n));
                    if ui.button("Add a name").clicked() {
                        w.names.others.push(Other::default());
                    }
                });
            });
            ui.add_space(4.0);
            let file = self.rows[i].item.info.kind != wmr_core::model::Kind::Book;
            if !file {
                note(ui, "There is no Witty file for books, so these names can't be stored.");
            } else if matches!(self.st.metadata, Mode::None | Mode::Standard) {
                note(ui, "Your jobs don't write Witty files now, so press “Save now” to store these.");
            }
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 26.0), Layout::right_to_left(Align::Center), |ui| {
                let changed = w.was.0 != w.names || w.was.1 != w.episode;
                save = primary(ui, "Save now", !busy && file).on_hover_text("Into the Witty file beside this one, without renaming").clicked();
                let r = ui.add_enabled(!busy && changed && file, egui::Button::new("Save with the rename").min_size(vec2(0.0, 26.0)));
                keep = r.on_hover_text("When Details are set to Witty or Both").clicked();
                close = ui.add(egui::Button::new("Cancel").min_size(vec2(0.0, 26.0))).clicked();
            });
        });
        wmr_ui::tour::put(ctx, "names", m.response.rect);
        close |= m.should_close();
        let (use_title, use_name) = (take.is_some(), name.is_some());
        if keep || save || use_title || use_name {
            let Some(mut w) = self.names.take() else { return };
            w.names.titles.retain(|t| !t.text.trim().is_empty());
            w.names.services.retain(|t| !t.shown().trim().is_empty());
            w.names.others.retain(|t| !t.title.trim().is_empty());
            w.names.companies.retain(|c| !c.name.trim().is_empty());
            w.names.own_companies |= w.names.companies != w.was.0.companies;
            w.episode.retain(|t| !t.text.trim().is_empty());
            let changed = w.was != (w.names.clone(), w.episode.clone());
            let here = &self.rows[i].item;
            let key = here.found.as_ref().map(job::show_key);
            let read = job::lookup_key(&here.read);
            let all = Arc::new(w.names);
            for r in &mut self.rows {
                let mine = r.id == w.id;
                let same = w.series && r.item.info.kind.is_series() && match (&key, &r.item.found) {
                    (Some(k), Some(f)) => job::show_key(f) == *k,
                    (None, None) => job::lookup_key(&r.item.read) == read,
                    _ => false,
                };
                if !mine && !same {
                    continue;
                }
                let it = r.edit();
                if changed || save {
                    it.names = Some(all.clone());
                }
                if let Some(t) = &take {
                    it.info.title = t.trim().to_owned();
                }
                if mine {
                    if w.series && (changed || save) {
                        it.titles = Some(w.episode.clone());
                    }
                    if let Some(t) = &name {
                        it.info.episode_title = t.trim().to_owned();
                    }
                }
            }
            if save {
                let it = self.rows[i].item.clone();
                let orders = it.found.as_ref().and_then(|f| self.orders.get(&job::show_key(f))).cloned().unwrap_or_default();
                self.start(Lane::Other);
                self.work.save_names(it, self.st.clone(), orders);
            }
            self.form.of = None;
            self.plan();
        } else if close {
            self.names = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    #[test]
    fn companies_with_logos() {
        let d = tempfile::tempdir().unwrap();
        let draw = |name: &str, c: [u8; 4]| {
            let p = d.path().join(name);
            let mut i = image::RgbaImage::new(300, 90);
            (30..270).for_each(|x| (25..65).for_each(|y| i.put_pixel(x, y, image::Rgba(if (x / 20) % 3 == 0 { [0; 4] } else { c }))));
            i.save(&p).unwrap();
            Logo::File(p)
        };
        let bad = d.path().join("bad.png");
        std::fs::write(&bad, "no picture").unwrap();
        let of = |n: &str, r: &str, logo| Company { name: n.into(), role: r.into(), logo, ..Company::default() };
        let list = vec![
            of("Harbor TV", "network", draw("black.png", [0, 0, 0, 255])),
            of("Lantern Works", "studio", draw("white.png", [255; 4])),
            of("Far and Wide", "distributor", Logo::None),
            of("Broken", "label", Logo::File(bad)),
        ];
        let it = Arc::new(Item::default());
        let mut h = egui_kittest::Harness::builder().with_size(vec2(620.0, 190.0)).build_ui_state(
            move |ui, (list, logos): &mut (Vec<Company>, Logos)| {
                logos.want(&ui.ctx().clone(), list, &it);
                company_rows(ui, list, logos);
            },
            (list, Logos::default()),
        );
        for _ in 0..200 {
            h.step();
            if h.state().1.seen.len() == 3 && h.state().1.seen.iter().all(|x| !matches!(x.1, Ok(None))) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.step();
        assert!(h.query_by_label("The logo of Harbor TV").is_some() && h.query_by_label("No logo is known").is_some());
        assert!(h.query_by_label_contains("can't be shown").is_some());
        if let Some(p) = std::env::var_os("WMR_SHOTS")
            && let Ok(i) = h.render()
        {
            i.save(std::path::Path::new(&p).join("companies.png")).unwrap();
        }
        let (list, logos) = h.state();
        assert_eq!(list.iter().map(|c| logos.failed(&c.logo)).collect::<Vec<_>>(), [false, false, false, true]);
        h.get_by_label("Remove Studio 2").click();
        h.step();
        h.step();
        assert_eq!(h.state().0.len(), 3);
    }
}
