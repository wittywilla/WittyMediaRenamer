//! One run for everything a file needs: after the names, what belongs with them, and at the end what came of it.
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use crate::app::{App, Tab};
use crate::bars::files;
use crate::guide::Report;
use crate::subs_page::{is_video, subtitles, tally};
use crate::work::{Id, Lane};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    /// What is beside the files already.
    Look,
    Find,
    Save,
    Chapters,
    /// The history learns what was added.
    Tell,
}

pub struct Run {
    ids: Vec<Id>,
    todo: VecDeque<Part>,
    report: Report,
    pub before: HashMap<PathBuf, u32>,
    pub saved: usize,
    pub failed: usize,
    subs: bool,
    chapters: bool,
    pub stopped: bool,
}

impl App {
    /// Whether chapters have a place that needs no video to be written again.
    pub fn chapters_fit(&self) -> bool {
        crate::guide::chapters_into(self.st.metadata).0
    }

    /// What the main button gets besides names, in words: "English subtitles and chapters".
    pub fn extras_said(&self) -> String {
        let mut v = Vec::new();
        if self.st.also_subtitles && !self.st.subtitle_languages.is_empty() {
            let l: Vec<String> = self.st.subtitle_languages.iter().map(|l| wmr_core::lang::name(l)).collect();
            v.push(format!("{} subtitles", l.join(" and ")));
        }
        if self.st.also_chapters && self.chapters_fit() {
            v.push("chapters".to_owned());
        }
        v.join(" and ")
    }

    /// After the names: the rest of the run, when there is one. Else the report is for now.
    pub fn go_on(&mut self, report: Report, ids: Vec<Id>) -> Option<Report> {
        let subs = self.st.also_subtitles && !self.st.subtitle_languages.is_empty();
        let chapters = self.st.also_chapters && self.chapters_fit();
        let ids: Vec<Id> = ids.into_iter().filter(|id| self.at(*id).is_some_and(|i| is_video(&self.rows[i]))).collect();
        if ids.is_empty() || !(subs || chapters) {
            return Some(report);
        }
        let mut todo = VecDeque::from([Part::Look]);
        if subs {
            todo.extend([Part::Find, Part::Save]);
        }
        if chapters {
            todo.push_back(Part::Chapters);
        }
        todo.push_back(Part::Tell);
        self.run = Some(Run { ids, todo, report, before: HashMap::new(), saved: 0, failed: 0, subs, chapters, stopped: false });
        None
    }

    /// The next part, once the one before it is through.
    pub fn run_on(&mut self) {
        while !self.held_up() {
            let Some(run) = &mut self.run else { return };
            let Some(part) = run.todo.pop_front() else { return self.run_done() };
            if run.stopped && part != Part::Tell {
                continue;
            }
            let ids = run.ids.clone();
            let batch = run.report.undo.as_ref().and_then(|u| self.held.get(u)).cloned();
            let rows: Vec<usize> = ids.iter().filter_map(|id| self.at(*id)).collect();
            let list = || rows.iter().map(|i| (self.rows[*i].id, self.rows[*i].item.clone())).collect::<Vec<_>>();
            match part {
                Part::Look => {
                    if let Some(b) = batch {
                        self.start(Lane::Rename);
                        self.work.beside(b);
                    }
                }
                Part::Find => {
                    let l = list();
                    self.start(Lane::Subs);
                    self.work.find_subs(l, self.st.clone());
                }
                Part::Save => {
                    self.save_subs_of(rows);
                }
                Part::Chapters => {
                    let l = list();
                    self.start(Lane::Chapters);
                    // Never into the videos: that can't be taken back.
                    self.work.find_chapters(l, self.st.clone(), Some((true, false)));
                }
                Part::Tell => {
                    let before = self.run.as_mut().map(|r| std::mem::take(&mut r.before)).unwrap_or_default();
                    if let Some(b) = batch {
                        self.start(Lane::Rename);
                        self.work.also_made(b, before, self.st.clone());
                    }
                }
            }
        }
    }

    /// What came of it all, in one message.
    fn run_done(&mut self) {
        let Some(run) = self.run.take() else { return };
        let rows: Vec<usize> = run.ids.iter().filter_map(|id| self.at(*id)).collect();
        let mut parts = Vec::new();
        let mut good = run.report.good && run.failed == 0 && !run.stopped;
        if run.subs {
            let t = tally(rows.iter().map(|i| &self.rows[*i]));
            parts.push(if t.saved == 0 && t.there > 0 { format!("{} there already", subtitles(t.there)) } else { format!("{} saved", subtitles(run.saved)) });
            if t.check > 0 {
                good = false;
                parts.push(format!("{} to check on the Subtitles page", subtitles(t.check)));
            }
            if t.missing > 0 {
                parts.push(format!("{} not found", subtitles(t.missing)));
            }
            if run.failed > 0 {
                parts.push(format!("{} not saved", subtitles(run.failed)));
            }
        }
        if run.chapters {
            let n = rows.iter().filter(|i| matches!(&self.rows[**i].set_note, Some(Ok(s)) if s.starts_with("Saved"))).count();
            parts.push(format!("chapters for {}", if n == 0 { "none".to_owned() } else { files(n) }));
        }
        if run.stopped {
            parts.push("the rest was stopped".into());
        }
        let mut more = parts.join(", ");
        if let Some(c) = more.get_mut(..1) {
            c.make_ascii_uppercase();
        }
        let more = format!("{more}. {}", run.report.more);
        let r = Report { good, more, ..run.report };
        if self.tab != Tab::Rename {
            self.toast(format!("{}. {}", r.head, r.more), r.good);
        }
        self.report = Some(r);
        self.dirty = true;
    }

    /// Files that just came are searched for without being asked, once there is time for it.
    pub fn search_new(&mut self) {
        if !self.fresh || self.setup.is_some() || self.held_up() || self.is_busy(Lane::Match) || self.is_busy(Lane::Scan) {
            return;
        }
        self.fresh = false;
        if self.rows.iter().any(|r| self.takes(r) && r.item.found.is_none() && r.why.is_none() && r.done.is_none()) {
            self.look_up(true);
        }
    }
}
