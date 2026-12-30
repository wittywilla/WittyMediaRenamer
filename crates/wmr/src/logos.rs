//! Who made a title, by their logos: in the details of the selected file, and on the title rows of By title.

use eframe::egui::{Rect, RichText, Sense, Ui, UiBuilder, vec2};
use wmr_core::companies::{Company, Logo, role_name};
use wmr_core::job::Item;
use wmr_ui::theme::colors;

use crate::app::App;

/// Room for one on a title's row.
pub const ROOM: f32 = 72.0;
/// So many in the details. The rest is said in words.
const MOST: usize = 6;
const ORDER: [&str; 7] = ["network", "channel", "studio", "label", "developer", "publisher", "distributor"];

/// Each company once, with all it did, the best known first.
fn makers(it: &Item) -> Vec<(Company, String)> {
    let Some(names) = it.names.as_ref().or(it.found.as_ref().map(|f| &f.names)) else { return Vec::new() };
    let mut all: Vec<&Company> = names.companies.iter().filter(|c| !c.name.trim().is_empty()).collect();
    all.sort_by_key(|c| ORDER.iter().position(|r| *r == c.role).unwrap_or(ORDER.len()));
    let mut out: Vec<(Company, String)> = Vec::new();
    for c in all {
        match out.iter_mut().find(|x| x.0.name == c.name) {
            Some((x, did)) => {
                *did = format!("{did}, {}", role_name(&c.role).to_lowercase());
                if x.logo == Logo::None {
                    x.logo = c.logo.clone();
                }
            }
            None => out.push((c.clone(), role_name(&c.role).to_owned())),
        }
    }
    out
}

/// The title's own logo, as if it were a company's.
fn own(it: &Item) -> Option<Company> {
    let f = it.found.as_ref().filter(|f| !f.logo.is_empty())?;
    Some(Company { name: f.title.clone(), logo: Logo::Url(f.logo.clone()), ..Company::default() })
}

/// The one for a title's row: who showed or made it, else its own.
pub fn first(it: &Item) -> Option<Company> {
    makers(it).into_iter().map(|x| x.0).find(|c| c.logo != Logo::None).or_else(|| own(it))
}

impl App {
    pub fn side_makers(&mut self, ui: &mut Ui, i: usize) {
        let it = self.rows[i].item.clone();
        let mut list = makers(&it);
        if self.st.logos {
            if let Some(o) = own(&it) {
                list.insert(0, (o, "Title".into()));
            }
        } else {
            list.iter_mut().for_each(|x| x.0.logo = Logo::None);
        }
        if list.is_empty() {
            return;
        }
        let k = colors(ui);
        let rest = list.split_off(list.len().min(MOST));
        let want: Vec<Company> = list.iter().map(|x| x.0.clone()).collect();
        self.logos.want(&ui.ctx().clone(), &want, &it);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
            for (c, did) in &list {
                let tip = format!("{did}: {}", c.name);
                if c.logo == Logo::None || self.logos.failed(&c.logo) {
                    ui.label(RichText::new(&c.name).size(12.0).color(k.dim)).on_hover_text(tip);
                } else {
                    ui.scope(|ui| self.logos.show(ui, c)).response.on_hover_text(tip);
                }
            }
            if !rest.is_empty() {
                let all: Vec<String> = rest.iter().map(|(c, did)| format!("{did}: {}", c.name)).collect();
                ui.label(RichText::new(format!("and {} more", rest.len())).size(12.0).color(k.faint)).on_hover_text(all.join("\n"));
            }
        });
    }

    pub fn row_logo(&mut self, ui: &mut Ui, r: Rect, i: usize, c: &Company) {
        let it = self.rows[i].item.clone();
        self.logos.want(&ui.ctx().clone(), std::slice::from_ref(c), &it);
        let mut ui = ui.new_child(UiBuilder::new().id_salt(("logo", self.rows[i].id)).max_rect(r).sense(Sense::hover()));
        self.logos.show(&mut ui, c);
    }
}
