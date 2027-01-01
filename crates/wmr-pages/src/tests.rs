use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use eframe::egui::{self, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use wmr_core::pace::{Choice, Place};
use wmr_core::settings::{Remember, use_data_dir};
use wmr_core::template::Style;

use super::*;

/// Everything goes in a folder of its own.
static DATA: LazyLock<PathBuf> = LazyLock::new(|| {
    let d = std::env::temp_dir().join(format!("wmr-pages-test-{}", std::process::id()));
    assert!(use_data_dir(&d));
    d
});

struct App {
    prefs: Prefs,
    setup: Setup,
    st: Settings,
    page: Page,
    asks: Vec<Ask>,
    done: bool,
}

fn found() -> (Parts, Versions) {
    let t = |p: &str, v: &str| Some((PathBuf::from(p), v.to_owned()));
    let v = [
        ("ffmpeg", t("/opt/homebrew/bin/ffmpeg", "ffmpeg version 8.0")),
        ("ffprobe", t("/opt/homebrew/bin/ffprobe", "ffprobe version 8.0")),
        ("HandBrakeCLI", None),
    ];
    (Parts::default(), v.into())
}

fn app(st: Settings, page: Page) -> App {
    LazyLock::force(&DATA);
    App { prefs: Prefs::new(&st), setup: Setup::new(), st, page, asks: Vec::new(), done: false }
}

fn open<'a>(a: App, size: (f32, f32), setup: bool) -> Harness<'a, App> {
    let theme = if a.st.light { egui::Theme::Light } else { egui::Theme::Dark };
    let mut h = Harness::builder()
        .with_size(egui::vec2(size.0, size.1))
        .with_theme(theme)
        .with_context_setup(wmr_ui::theme::setup)
        .build_ui_state(
            move |ui, a: &mut App| {
                let fill = ui.visuals().panel_fill;
                egui::Frame::new().fill(fill).inner_margin(12).show(ui, |ui| {
                    if setup {
                        ui.set_min_size(ui.available_size());
                        if !a.done {
                            let (asks, done) = a.setup.show(ui.ctx(), &mut a.st);
                            a.asks.extend(asks);
                            a.done = done;
                        }
                    } else {
                        let asks = a.prefs.show(ui, &mut a.st, &mut a.page);
                        a.asks.extend(asks);
                    }
                });
            },
            a,
        );
    h.run();
    h
}

fn prefs<'a>(st: Settings, page: Page) -> Harness<'a, App> {
    open(app(st, page), (900.0, 560.0), false)
}

fn click(h: &mut Harness<'_, App>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).scroll_to_me();
    h.run();
    h.get_by_role_and_label(role, label).click();
    h.run();
}

/// Replaces what is in a text box.
fn write(h: &mut Harness<'_, App>, label: &str, text: &str) {
    let hidden = h.query_by_role_and_label(Role::PasswordInput, label).is_some();
    let role = if hidden { Role::PasswordInput } else { Role::TextInput };
    h.get_by_role_and_label(role, label).focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    h.get_by_role_and_label(role, label).type_text(text);
    h.run();
}

#[test]
fn every_page_opens_from_the_list() {
    let mut h = prefs(Settings::default(), Page::General);
    for p in Page::ALL {
        click(&mut h, Role::Button, p.label());
        assert_eq!(h.state().page, p);
    }
    // Only looking changes nothing.
    assert_eq!(h.state().asks, [Ask::CheckTools]);
}

#[test]
fn the_search_leads_to_every_setting() {
    for (page, label, _) in INDEX {
        let mut h = prefs(Settings::default(), Page::Logs);
        h.state_mut().prefs.find = (*label).to_owned();
        h.run();
        assert!(hits(label).contains(&(*page, *label)), "{label} isn't found");
        h.get_all_by_role_and_label(Role::Button, label).next().unwrap().click();
        h.step();
        h.step();
        h.step();
        assert_eq!(h.state().page, *page, "{label}");
        // A goal is only taken up by the setting itself.
        let marked = h.ctx.data(|d| d.get_temp::<parts::Goal>(parts::goal_id())).unwrap();
        assert!(marked.until.is_some(), "{label} isn't on its page");
    }
    assert!(hits("fdk").contains(&(Page::Tools, "Nonfree parts")));
    assert!(hits("no such thing").is_empty());
}

#[test]
fn search_by_keyboard() {
    let mut h = prefs(Settings::default(), Page::General);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Find a setting").type_text("webdav nas");
    h.run();
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().page, Page::Files);
}

#[test]
fn general() {
    let mut h = prefs(Settings::default(), Page::General);
    click(&mut h, Role::RadioButton, "Light");
    assert!(h.state().st.light);
    click(&mut h, Role::RadioButton, "Both together");
    assert_eq!(h.state().st.metadata, wmr_core::metadata::Mode::Both);
    write(&mut h, "Renamed files go to", "/out");
    assert_eq!(h.state().st.output, "/out");
    click(&mut h, Role::Button, "Renamed files go to: clear");
    assert_eq!(h.state().st.output, "");
    assert!(h.state().asks.iter().all(|a| *a == Ask::Changed));
    let mut h = prefs(Settings::default(), Page::Details);
    click(&mut h, Role::Button, "Remove English");
    assert!(h.state().st.subtitle_languages.is_empty());
}

#[test]
fn each_part_is_left_out_and_taken_back() {
    use wmr_core::metadata::Mode;
    let mut h = prefs(Settings { style: Style::Plex, metadata: Mode::None, ..Settings::default() }, Page::General);
    // Greyed out while nothing of it is saved. Subtitles still can be.
    for n in ["Info", "Pictures"] {
        assert!(h.get_by_role_and_label(Role::CheckBox, n).accesskit_node().is_disabled());
    }
    assert!(!h.get_by_role_and_label(Role::CheckBox, "Subtitles").accesskit_node().is_disabled());
    h.get_by_role_and_label(Role::CheckBox, "Pictures").click();
    h.run();
    assert_eq!(h.state().st.metadata, Mode::None);
    click(&mut h, Role::RadioButton, "Both together");
    let st = &h.state().st;
    assert_eq!((st.metadata, st.story, st.artwork, st.also_subtitles), (Mode::Both, true, true, true));
    click(&mut h, Role::CheckBox, "Subtitles");
    assert!(!h.state().st.also_subtitles);
}

#[test]
fn a_key_is_typed_and_hidden() {
    let mut h = prefs(Settings::default(), Page::Keys);
    write(&mut h, "TMDB key", "not-a-real-key");
    assert_eq!(h.state().st.tmdb_key, "not-a-real-key");
    assert!(h.state().asks.contains(&Ask::Changed));
    let shown = h.get_by_role_and_label(Role::PasswordInput, "TMDB key").value().unwrap_or_default();
    assert!(!shown.contains("real"), "{shown}");
}

#[test]
fn signs_in_without_keeping_the_password() {
    let mut h = prefs(Settings { opensubtitles_key: "test-key".into(), ..Settings::default() }, Page::Keys);
    write(&mut h, "OpenSubtitles user name", "someone");
    write(&mut h, "OpenSubtitles password", "test-only");
    click(&mut h, Role::Button, "Sign in");
    let asked = h.state().asks.iter().find(|a| matches!(a, Ask::SignIn { .. })).cloned().unwrap();
    let all = Ask::SignIn { key: "test-key".into(), user: "someone".into(), password: "test-only".into() };
    assert_eq!(asked, all);
    assert_eq!(format!("{asked:?}"), "SignIn");
    assert!(h.state().prefs.held.password.is_empty());
    h.state_mut().prefs.signed_in(Err("wrong password".into()));
    h.run();
    assert!(h.query_by_label_contains("Not signed in: wrong password").is_some());
    h.state_mut().prefs.signed_in(Ok("token".into()));
    h.run();
    assert_eq!(h.state().st.opensubtitles_token, "token");
    click(&mut h, Role::Button, "Sign out");
    assert!(h.state().st.opensubtitles_token.is_empty());
}

#[test]
fn history_is_cleared_only_when_confirmed() {
    let mut h = prefs(Settings::default(), Page::Files);
    click(&mut h, Role::CheckBox, "Rename history");
    click(&mut h, Role::CheckBox, "Record in each folder");
    assert!(!h.state().st.keep_history && !h.state().st.record_files);
    click(&mut h, Role::RadioButton, "Never");
    assert_eq!(h.state().st.import_records, Remember::Never);
    click(&mut h, Role::Button, "Clear history…");
    click(&mut h, Role::Button, "Keep it");
    assert!(!h.state().asks.contains(&Ask::ClearHistory));
    click(&mut h, Role::Button, "Clear history…");
    click(&mut h, Role::Button, "Clear it");
    assert!(h.state().asks.contains(&Ask::ClearHistory));
    click(&mut h, Role::Button, "Servers…");
    assert!(h.state().asks.contains(&Ask::OpenNetwork));
}

#[test]
fn a_pause_is_changed_and_put_back() {
    let mut h = prefs(Settings::default(), Page::Pace);
    h.get_by_label("Hard disk: wait after a file, in milliseconds").click();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("40".into()));
    h.key_press(egui::Key::Enter);
    h.run();
    assert_eq!(h.state().st.paces[&Place::Hdd].between, 40);
    assert_eq!(h.state().st.paces[&Place::Hdd].every, 500);
    assert!(h.query_by_label("about 41 s").is_some());
    click(&mut h, Role::Button, "Hard disk: back to the preset");
    assert!(h.state().st.paces.is_empty());
    click(&mut h, Role::RadioButton, "Always as for");
    assert_eq!(h.state().st.pace, Choice::As(Place::Hdd));
    assert!(h.query_by_label_contains("1,000 files: about 16 s of waiting").is_some());
    click(&mut h, Role::RadioButton, "Off");
    assert_eq!(h.state().st.pace, Choice::Off);
}

#[test]
fn says_how_long() {
    let s = |ms| pace::say(std::time::Duration::from_millis(ms));
    assert_eq!([s(0), s(200), s(20_000), s(59_800)], ["none", "under 1 s", "about 20 s", "about 1 min"]);
    assert_eq!([s(80_000), s(3_720_000)], ["about 1 min 20 s", "about 1 h 2 min"]);
}

#[test]
fn tools_are_shown_and_put_back() {
    let st = Settings { ffmpeg: "/gone/ffmpeg".into(), ..Settings::default() };
    let mut h = open(app(st, Page::Tools), (1280.0, 800.0), false);
    assert_eq!(h.state().asks, [Ask::CheckTools]);
    let (p, v) = found();
    h.state_mut().prefs.tools(p, v);
    h.run();
    assert!(h.query_by_label("ffmpeg version 8.0").is_some());
    assert!(h.query_by_label("Not found").is_some());
    assert!(h.query_by_label_contains("/gone/ffmpeg isn't there").is_some());
    assert!(h.query_by_label_contains("has no nonfree parts").is_some());
    h.state_mut().asks.clear();
    click(&mut h, Role::Button, "Find FFmpeg automatically");
    assert_eq!(h.state().st.ffmpeg, "");
    assert_eq!(h.state().asks, [Ask::Changed, Ask::CheckTools]);
    let (_, v) = found();
    h.state_mut().prefs.tools(Parts { nonfree: true, fdk_aac: true }, v);
    click(&mut h, Role::Button, "Use a build with nonfree parts");
    assert!(h.query_by_label_contains("don't pass it on").is_some());
    assert!(h.query_by_label("Choose the FFmpeg you built").is_some());
}

#[test]
fn a_wrong_pattern_is_shown_and_not_used() {
    let mut h = prefs(Settings::default(), Page::Names);
    click(&mut h, Role::Button, "Change Movie");
    write(&mut h, "File name", "{title} [{year}]");
    let movie = |h: &Harness<'_, App>| h.state().st.pattern(wmr_core::model::Kind::Movie);
    assert_eq!(h.state().st.naming(), "WittyMediaServer - Custom");
    assert_eq!(movie(&h), "{title}< ({year})>/{title} [{year}]");
    assert!(h.query_by_label("Big Buck Bunny (2008)/Big Buck Bunny [2008]").is_some());
    write(&mut h, "File name", "{titel}");
    assert!(h.query_by_label_contains("There is no value called “titel”").is_some());
    assert_eq!(movie(&h), "{title}< ({year})>/{title} [{year}]");
    write(&mut h, "File name", "{title}");
    click(&mut h, Role::Button, "Resolution");
    assert_eq!(movie(&h), "{title}< ({year})>/{title}< - {resolution}>");
    click(&mut h, Role::Button, "Back to how WittyMediaServer names it");
    assert_eq!(movie(&h), Style::Witty.pattern(wmr_core::model::Kind::Movie));
}

#[test]
fn everything_found_is_one_switch() {
    let mut h = prefs(Settings::default(), Page::Details);
    click(&mut h, Role::CheckBox, "Logos and other names");
    let st = &h.state().st;
    assert!(st.artwork && !st.logos && !st.every_service && !st.everything());
    click(&mut h, Role::CheckBox, "Logos and other names");
    assert!(h.state().st.everything());
}

#[test]
fn presets_are_saved_renamed_and_deleted() {
    let mut h = prefs(Settings { style: Style::Plex, ..Settings::default() }, Page::Names);
    click(&mut h, Role::Button, "Save as new…");
    write(&mut h, "Name of the preset", "Plex with IDs");
    click(&mut h, Role::Button, "Save");
    assert!(h.query_by_label("There is one with that name").is_some());
    write(&mut h, "Name of the preset", "Shelf");
    click(&mut h, Role::Button, "Save");
    assert_eq!(h.state().st.naming(), "Shelf");
    click(&mut h, Role::Button, "Rename…");
    write(&mut h, "Name of the preset", "Attic");
    click(&mut h, Role::Button, "Save");
    assert_eq!((h.state().st.naming(), h.state().st.presets.len()), ("Attic", 1));
    click(&mut h, Role::Button, "Delete");
    assert_eq!((h.state().st.style, h.state().st.presets.len()), (Style::Plex, 0));
}

#[test]
fn odd_characters_are_changed_or_kept() {
    use wmr_core::chars::Way;
    let mut h = prefs(Settings::default(), Page::Names);
    assert!(h.query_by_label("What Is Art - Part 1-2").is_some());
    click(&mut h, Role::RadioButton, "Keep");
    assert_eq!(h.state().st.chars.way, Way::Keep);
    assert!(h.query_by_label("What Is Art - Part 1-2").is_some(), "the others stay to compare with");
    assert!(h.query_by_label_contains("/ is never kept").is_some());
    // A sign that can't be stored isn't taken as a replacement.
    write(&mut h, "Instead of :", " ~*");
    assert_eq!(h.state().st.chars.own[&':'], " ~");
    assert!(h.query_by_label("What Is Art? ~ Part 1-2").is_some());
    assert!(h.state().asks.contains(&Ask::Changed));
    click(&mut h, Role::Button, "My replacements: remove them all");
    assert!(h.state().st.chars.own.is_empty());
}

#[test]
fn a_missing_log_folder_is_said() {
    let a = app(Settings { log_dir: "/no/such/folder".into(), ..Settings::default() }, Page::Logs);
    wmr_core::log::start(&a.st);
    let mut h = open(a, (900.0, 560.0), false);
    assert!(h.query_by_label("The chosen log folder isn't there").is_some());
    h.get_all_by_role_and_label(Role::Button, "Open").next().unwrap().click();
    h.run();
    assert_eq!(h.state().asks, [Ask::OpenFolder(wmr_core::log::local_dir())]);
    click(&mut h, Role::Button, "Back to the default");
    assert_eq!(h.state().st.log_dir, "");
    assert!(h.state().asks.ends_with(&[Ask::Changed, Ask::RestartLog]));
    assert!(h.query_by_label("The chosen log folder isn't there").is_none());
}

#[test]
fn licenses_are_built_in() {
    let mut h = prefs(Settings::default(), Page::Credits);
    click(&mut h, Role::Button, "This app: AGPL 3.0");
    assert!(h.query_by_label_contains("GNU AFFERO GENERAL PUBLIC LICENSE").is_some());
    let p = credits::pieces("By [Rasmus](https://rsms.me/), **see** https://example.com/a.");
    assert_eq!(p[1], ("Rasmus".into(), Some("https://rsms.me/".into())));
    assert_eq!(p[2].0, ", see ");
    assert_eq!(p[3].1.as_deref(), Some("https://example.com/a"));
}

#[test]
fn setup_goes_to_the_end() {
    let mut h = open(app(Settings::default(), Page::General), (900.0, 560.0), true);
    click(&mut h, Role::RadioButton, "Plex, Jellyfin, Emby or Kodi");
    assert_eq!((h.state().st.style, h.state().st.metadata), (Style::Servers, wmr_core::metadata::Mode::Standard));
    click(&mut h, Role::RadioButton, "Both together");
    // Another player leaves the choice of both alone.
    click(&mut h, Role::RadioButton, "I just open the files");
    assert_eq!((h.state().st.style, h.state().st.metadata), (Style::InPlace, wmr_core::metadata::Mode::Both));
    click(&mut h, Role::CheckBox, "Info");
    assert!(h.state().st.want() == wmr_core::metadata::Want { info: false, pictures: true });
    assert!(h.query_by_label_contains("Night Ferry (1987).wittyinfo, Night Ferry (1987)-poster.jpg").is_some());
    // As many languages as wanted, one after the other from the same list.
    click(&mut h, Role::Button, "Languages of subtitles");
    click(&mut h, Role::CheckBox, "Arabic");
    click(&mut h, Role::CheckBox, "Bulgarian");
    assert_eq!(h.state().st.subtitle_languages.len(), 3);
    h.key_press(egui::Key::Escape);
    h.run();
    click(&mut h, Role::Button, "Remove English");
    assert_eq!(h.state().st.subtitle_languages.len(), 2);
    click(&mut h, Role::Button, "More choices…");
    click(&mut h, Role::Button, "Next");
    write(&mut h, "TheTVDB key", "not-a-real-key");
    click(&mut h, Role::Button, "Next");
    click(&mut h, Role::CheckBox, "Record in each folder");
    click(&mut h, Role::Button, "Next");
    assert!(h.state().asks.contains(&Ask::CheckTools));
    let (p, v) = found();
    h.state_mut().setup.tools(p, v);
    h.run();
    assert!(h.query_by_label_contains("has no nonfree parts").is_some());
    click(&mut h, Role::Button, "Next");
    click(&mut h, Role::Button, "Next");
    assert!(!h.state().st.set_up);
    click(&mut h, Role::Button, "Finish");
    let a = h.state();
    assert!(a.done && a.st.set_up && !a.st.record_files);
    assert_eq!(a.st.tvdb_key, "not-a-real-key");
    assert_eq!(a.asks.last(), Some(&Ask::Changed));
}

#[test]
fn setup_can_be_passed_over() {
    let mut h = open(app(Settings::default(), Page::General), (900.0, 560.0), true);
    click(&mut h, Role::Button, "Next");
    click(&mut h, Role::RadioButton, "Edit in the list");
    click(&mut h, Role::RadioButton, "Comfortable");
    click(&mut h, Role::RadioButton, "Light");
    assert!(!h.state().done && h.state().st.light && h.state().st.layout == wmr_core::settings::Layout::Row && h.state().st.comfortable);
    click(&mut h, Role::Button, "Start");
    assert!(h.state().done && h.state().st.set_up);
}

/// Every button and box has a name for a screen reader.
#[test]
fn everything_has_a_name() {
    let check = |h: &Harness<'_, App>, at: &str| {
        for n in h.root().children_recursive() {
            let n = n.accesskit_node();
            let named = [n.label(), n.value()].into_iter().flatten().any(|s| !s.trim().is_empty());
            let control = matches!(
                n.role(),
                Role::Button
                    | Role::TextInput
                    | Role::PasswordInput
                    | Role::CheckBox
                    | Role::RadioButton
                    | Role::ComboBox
                    | Role::SpinButton
                    | Role::Link
            );
            assert!(!control || named, "{at}: a {:?} without a name", n.role());
        }
    };
    for p in Page::ALL {
        let st = Settings { style: Style::Custom, ..Settings::default() };
        check(&prefs(st, p), p.label());
    }
    let mut h = open(app(Settings::default(), Page::General), (900.0, 560.0), true);
    for i in 0..6 {
        check(&h, "setup");
        click(&mut h, Role::Button, if i == 0 { "More choices…" } else { "Next" });
    }
}

fn pictures(light: bool, size: (f32, f32)) {
    let out = std::env::var_os("WMR_PICTURES").map_or_else(|| DATA.join("pictures"), PathBuf::from);
    std::fs::create_dir_all(&out).unwrap();
    let tail = format!("{}-{}", if light { "light" } else { "dark" }, size.0);
    let save = |h: &mut Harness<'_, App>, name: &str| {
        h.remove_cursor();
        h.run();
        h.render().unwrap().save(Path::new(&out).join(format!("{name}-{tail}.png"))).unwrap();
    };
    let st = || Settings { light, ..Settings::default() };
    for p in Page::ALL {
        let mut h = open(app(st(), p), size, false);
        let (parts, v) = found();
        h.state_mut().prefs.tools(parts, v);
        save(&mut h, &format!("{p:?}").to_lowercase());
        match p {
            Page::Names => {
                write(&mut h, "File name", "{title}< ({year})> - {season}x{episode:02}");
                click(&mut h, Role::Button, "Save as new…");
                save(&mut h, "names-own");
            }
            Page::Keys => {
                click(&mut h, Role::Link, "libretro database");
                save(&mut h, "keys-end");
            }
            Page::Tools => {
                click(&mut h, Role::Button, "Use a build with nonfree parts");
                save(&mut h, "tools-guide");
            }
            Page::Files => {
                click(&mut h, Role::Button, "Clear history…");
                save(&mut h, "files-clear");
            }
            Page::General => {
                h.state_mut().prefs.find = "subtitles".into();
                save(&mut h, "general-find");
            }
            _ => {}
        }
    }
    let mut h = open(app(st(), Page::General), size, true);
    for i in 0..7 {
        let (parts, v) = found();
        h.state_mut().setup.tools(parts, v);
        save(&mut h, &format!("setup{i}"));
        if i < 6 {
            click(&mut h, Role::Button, if i == 0 { "More choices…" } else { "Next" });
        }
    }
    let langs = ["en", "ja", "es", "fr", "de"].map(String::from).to_vec();
    let mut h = open(app(Settings { metadata: wmr_core::metadata::Mode::Both, subtitle_languages: langs, ..st() }, Page::General), size, true);
    save(&mut h, "setup-both");
    click(&mut h, Role::Button, "Next");
    save(&mut h, "setup-look");
    let none = Settings { metadata: wmr_core::metadata::Mode::None, ..st() };
    save(&mut open(app(none, Page::General), size, true), "setup-none");
    // As much larger as it goes.
    let large = Settings { style: Style::Plex, metadata: wmr_core::metadata::Mode::Standard, ..st() };
    save(&mut open(app(large, Page::General), (size.0 / 1.5, size.1 / 1.5), true), "setup-large");
}

#[test]
#[ignore = "needs a graphics card; writes to WMR_PICTURES"]
fn pictures_dark_small() {
    pictures(false, (900.0, 560.0));
}

#[test]
#[ignore = "needs a graphics card; writes to WMR_PICTURES"]
fn pictures_dark_large() {
    pictures(false, (1280.0, 800.0));
}

#[test]
#[ignore = "needs a graphics card; writes to WMR_PICTURES"]
fn pictures_light_small() {
    pictures(true, (900.0, 560.0));
}

#[test]
#[ignore = "needs a graphics card; writes to WMR_PICTURES"]
fn pictures_light_large() {
    pictures(true, (1280.0, 800.0));
}

/// What is on looks on, also when the pointer is somewhere else.
#[test]
fn a_tick_is_seen_without_the_pointer() {
    for light in [false, true] {
        let drawn = |on: bool, over: bool| {
            let mut h = Harness::builder()
                .with_size(egui::vec2(200.0, 40.0))
                .with_theme(if light { egui::Theme::Light } else { egui::Theme::Dark })
                .with_context_setup(wmr_ui::theme::setup)
                .build_ui(move |ui| {
                    let mut on = on;
                    parts::tick(ui, &mut on, "Studios");
                });
            if over {
                h.get_by_role_and_label(Role::CheckBox, "Studios").hover();
            }
            h.run();
            let k = wmr_ui::theme::colors_of(&h.ctx.global_style().visuals);
            let near = |p: &image::Rgba<u8>, c: egui::Color32| (0..3).all(|i| p.0[i].abs_diff(c.to_array()[i]) < 12);
            let img = h.render().unwrap();
            let count = |c| img.pixels().filter(|p| near(p, c)).count();
            (count(k.accent), count(k.text))
        };
        let (on, label) = drawn(true, false);
        assert!(on > 80, "only {on} points are filled");
        assert!(label > 20, "the label can't be read");
        assert_eq!(drawn(true, true).0, on);
        assert_eq!(drawn(false, false).0, 0);
    }
}
