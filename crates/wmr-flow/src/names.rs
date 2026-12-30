//! Names new files in watched folders by themselves. Only those that are surely known get a name: the rest is left, and
//! listed with the reason. What lay in a folder before this was turned on is never touched.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rusqlite::params;
use wmr_core::job::{self, Item, Numbering, Order2};
use wmr_core::lookup::{self, Found, Order};
use wmr_core::model::Info;
use wmr_core::record::Db;
use wmr_core::rename::Action;
use wmr_core::settings::Settings;
use wmr_core::{disk, log, titles, vet};

use crate::office::{Folder, Office, Running, State};
use crate::store::{self, R, e};
use crate::{facts, places, watch};

/// What a file is, when that is sure.
pub type Known = Option<(Found, Vec<Order>)>;
/// Asks for it: online, or in a test from what the test says.
pub type Ask<'a> = &'a dyn Fn(&Settings, &Path, &Info) -> Result<Known, String>;

/// Files that nobody could be sure about are asked about once. When a service can't be reached, again after this.
const AGAIN: Duration = Duration::from_secs(600);

pub fn online(st: &Settings, path: &Path, info: &Info) -> Result<Known, String> {
    let (_, Some(mut best)) = job::find(st, path, info)? else { return Ok(None) };
    let orders = if best.kind.is_series() { lookup::orders(st, &best)? } else { Vec::new() };
    titles::episodes(st, &mut best, &orders);
    // Odd data is for a person to look at.
    Ok(vet::title(&best, &orders).is_empty().then_some((best, orders)))
}

impl Office {
    pub fn names_on(&self) -> R<bool> {
        Ok(store::get(&self.db(), "names")?.unwrap_or(false))
    }

    /// Turned off, it forgets what was there: files that come meanwhile aren't new when it is turned on again.
    pub fn set_names(&self, on: bool) -> R<()> {
        let c = self.db();
        store::set(&c, "names", &on)?;
        if !on {
            store::set(&c, "names-since", &Vec::<String>::new())?;
            c.execute("DELETE FROM named WHERE said=''", []).map_err(e)?;
        }
        drop(c);
        self.changed();
        Ok(())
    }

    fn know(&self, folder: &str, files: &[(PathBuf, String)]) -> R<()> {
        let now = self.now();
        let mut c = self.db();
        let t = c.transaction().map_err(e)?;
        for (p, said) in files {
            t.execute(
                "INSERT OR REPLACE INTO named VALUES(?1,?2,?3,?4)",
                params![p.to_string_lossy(), folder, now, said],
            )
            .map_err(e)?;
        }
        t.commit().map_err(e)?;
        drop(c);
        self.changed();
        Ok(())
    }

    /// The latest first: files that got a name, or that were left and why.
    pub fn named(&self, left: bool, most: u32) -> R<Vec<(PathBuf, i64, String)>> {
        let c = self.db();
        let mut q = c.prepare_cached("SELECT path, at, said FROM named WHERE said<>'' AND (said<>'named')=?1 ORDER BY at DESC, path LIMIT ?2").map_err(e)?;
        q.query_map(params![left, most], |r| Ok((PathBuf::from(r.get::<_, String>(0)?), r.get(1)?, r.get(2)?)))
            .map_err(e)?
            .collect::<Result<_, _>>()
            .map_err(e)
    }

    fn is_dealt_with(&self, p: &Path) -> bool {
        let p = p.to_string_lossy();
        // A file this program made has the name it was made for.
        let q = "SELECT EXISTS(SELECT 1 FROM named WHERE path=?1) OR EXISTS(SELECT 1 FROM history WHERE result=?1)";
        self.db().query_row(q, [p], |r| r.get(0)).unwrap_or(true)
    }
}

/// Its folders may still have to be made: the last that is there tells where they will be.
fn leads_into(to: &Path, root: &Path) -> bool {
    to.starts_with(root)
        && to.ancestors().skip(1).find(|a| places::is_there(a) == Some(true)).is_some_and(|a| places::within(a, root))
}

#[derive(Default)]
pub struct Namer {
    due: HashMap<String, Instant>,
    /// New files, their size and time, and since when those are the same.
    fresh: HashMap<PathBuf, (String, (u64, i64), Instant)>,
    later: Option<Instant>,
    pub problem: Option<String>,
}

impl Namer {
    pub fn hurry(&mut self) {
        self.due.clear();
        self.later = None;
    }

    /// One look: finds what is new, and names what stayed the same for long enough. Gives how many got a name.
    pub fn round(&mut self, o: &Office, st: &Settings, ask: Ask, db: Option<&mut Db>, stop: &AtomicBool) -> R<usize> {
        let folders: Vec<Folder> = o.folders()?.into_iter().filter(|f| f.on).collect();
        self.fresh.retain(|_, f| folders.iter().any(|x| x.id == f.0));
        for f in &folders {
            if self.due.get(&f.id).is_none_or(|t| *t <= Instant::now()) {
                let wait = if watch::is_near(&f.path) { 60 } else { u64::from(f.every.max(1)) * 60 };
                self.due.insert(f.id.clone(), Instant::now() + Duration::from_secs(wait));
                self.look(o, f, stop)?;
            }
        }
        // Paused, it still learns what came, and names that later.
        if o.running()? != Running::Yes || self.later.is_some_and(|t| t > Instant::now()) {
            return Ok(0);
        }
        let busy: HashSet<PathBuf> = o
            .queue(Some(State::Running), 0, 100)?
            .into_iter()
            .chain(o.queue(Some(State::Placing), 0, 100)?)
            .map(|j| j.path)
            .collect();
        let mut ready: HashMap<String, Vec<PathBuf>> = HashMap::new();
        self.fresh.retain(|p, (id, was, since)| match facts::stat(p) {
            Err(_) => false,
            Ok(now) if now != *was => {
                (*was, *since) = (now, Instant::now());
                true
            }
            Ok(_) => {
                let f = folders.iter().find(|f| f.id == *id);
                if f.is_some_and(|f| since.elapsed().as_secs() >= u64::from(f.settle)) && !busy.contains(p) {
                    ready.entry(id.clone()).or_default().push(p.clone());
                }
                true
            }
        });
        let mut n = 0;
        let mut db = db;
        for f in &folders {
            if let Some(files) = ready.remove(&f.id) {
                n += self.name(o, f, files, st, ask, db.as_deref_mut(), stop)?;
            }
        }
        Ok(n)
    }

    fn look(&mut self, o: &Office, f: &Folder, stop: &AtomicBool) -> R<()> {
        let mut all = Vec::new();
        job::scan(std::slice::from_ref(&f.path), stop, |p| all.push(p));
        if stop.load(Ordering::Relaxed) || places::is_there(&f.path) != Some(true) {
            return Ok(());
        }
        let mut since: Vec<String> = store::get(&o.db(), "names-since")?.unwrap_or_default();
        if !since.contains(&f.id) {
            // All that is there already stays as it is.
            let known: Vec<_> = all.into_iter().filter(|p| !o.is_dealt_with(p)).map(|p| (p, String::new())).collect();
            o.know(&f.id, &known)?;
            since.push(f.id.clone());
            return store::set(&o.db(), "names-since", &since);
        }
        for p in all {
            if !self.fresh.contains_key(&p)
                && places::within(&p, &f.path)
                && !o.is_dealt_with(&p)
                && let Ok(s) = facts::stat(&p)
            {
                self.fresh.insert(p, (f.id.clone(), s, Instant::now()));
            }
        }
        Ok(())
    }

    #[expect(clippy::too_many_arguments)]
    fn name(
        &mut self,
        o: &Office,
        f: &Folder,
        files: Vec<PathBuf>,
        st: &Settings,
        ask: Ask,
        mut db: Option<&mut Db>,
        stop: &AtomicBool,
    ) -> R<usize> {
        // They stay in the watched folder.
        let st = Settings { output: String::new(), ..st.clone() };
        let mut groups: Vec<(String, Vec<Item>)> = Vec::new();
        for p in files {
            let it = Item::new(p, None);
            let key = job::lookup_key(&it.info);
            match groups.iter_mut().find(|g| g.0 == key) {
                Some(g) => g.1.push(it),
                None => groups.push((key, vec![it])),
            }
        }
        let mut done = 0;
        for (_, mut items) in groups {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let known = match ask(&st, &items[0].path, &items[0].read) {
                Ok(k) => k,
                Err(why) => {
                    log::failure("A new file couldn't be looked up", &why);
                    (self.later, self.problem) = (Some(Instant::now() + AGAIN), Some(why));
                    break;
                }
            };
            self.problem = None;
            let mut said: Vec<(PathBuf, String)> = Vec::new();
            let mut jobs: Vec<(Item, PathBuf)> = Vec::new();
            let mut orders = HashMap::new();
            if let Some((found, os)) = known {
                for it in &mut items {
                    job::take(it, &found, &os, &Numbering::default());
                }
                orders.insert(job::show_key(&found), os);
                for it in items {
                    let why = match job::new_path(&it, &st) {
                        _ if !it.problem.is_empty() => it.problem.clone(),
                        Err(why) => why,
                        Ok(to) if to == it.path => "named".into(),
                        Ok(to) if disk::symlink_metadata(&to).is_ok() || jobs.iter().any(|j| j.1 == to) => {
                            "There is a file with its new name already".into()
                        }
                        Ok(to) if !leads_into(&to, &f.path) => {
                            "Its new name would lead out of the watched folder".into()
                        }
                        Ok(to) => {
                            jobs.push((it, to));
                            continue;
                        }
                    };
                    said.push((it.path, why));
                }
            } else {
                said.extend(items.into_iter().map(|it| (it.path, "It isn't sure what this is".to_owned())));
            }
            if !jobs.is_empty() {
                let out = job::run(
                    &jobs,
                    &st,
                    Order2 { action: Action::Move, metadata: st.metadata },
                    &orders,
                    db.as_deref_mut(),
                    |_, _, _| true,
                )?;
                for (it, _) in &jobs {
                    match out.moved.get(&it.path) {
                        // Taken back by a person, it stays as it was before.
                        Some(to) => said.extend([(to.clone(), "named".into()), (it.path.clone(), String::new())]),
                        None => said.push((
                            it.path.clone(),
                            out.failed
                                .iter()
                                .find(|x| x.0.from == it.path)
                                .map_or("It couldn't be renamed".into(), |x| x.1.clone()),
                        )),
                    }
                }
                done += out.moved.len();
            }
            said.iter().for_each(|(p, _)| drop(self.fresh.remove(p)));
            o.know(&f.id, &said)?;
        }
        Ok(done)
    }
}
