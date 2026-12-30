//! Which names files get: a ready-made style, or a preset of a person's own that began as one.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::Kind;
use crate::settings::Settings;
use crate::template::{Style, pattern_for};

/// A person's own names. Kinds it doesn't have are named as `base` does.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preset {
    pub name: String,
    pub base: Style,
    pub patterns: BTreeMap<String, String>,
}

/// More than anyone reads in a list.
const LONGEST: usize = 60;

impl Settings {
    /// The own preset in use, if it is one.
    pub fn preset(&self) -> Option<&Preset> {
        if self.style == Style::Custom { self.presets.iter().find(|p| p.name == self.preset) } else { None }
    }

    /// The ready-made style in use, or the one the own preset began as.
    pub fn base_style(&self) -> Style {
        match self.preset() {
            Some(p) => p.base,
            None if self.style == Style::Custom => Style::Witty,
            None => self.style,
        }
    }

    pub fn naming(&self) -> &str {
        self.preset().map_or(self.style.label(), |p| &p.name)
    }

    pub fn pattern(&self, kind: Kind) -> String {
        match self.preset() {
            Some(p) => p.patterns.get(kind.key()).filter(|x| !x.trim().is_empty()).cloned().unwrap_or_else(|| p.base.pattern(kind).into()),
            None => pattern_for(self.style, kind, &self.patterns),
        }
    }

    pub fn use_preset(&mut self, name: &str) {
        self.style = Style::Custom;
        name.clone_into(&mut self.preset);
    }

    /// Patterns of one's own from before there were presets become one.
    pub fn old_patterns(&mut self) {
        if self.preset().is_none() && (!self.patterns.is_empty() || self.style == Style::Custom) {
            let name = self.free_name("My own patterns");
            let patterns = std::mem::take(&mut self.patterns);
            self.presets.push(Preset { name: name.clone(), base: Style::Witty, patterns });
            if self.style == Style::Custom {
                self.preset = name;
            }
        }
    }

    fn taken(&self, name: &str) -> bool {
        let same = |n: &str| n.to_lowercase() == name.to_lowercase();
        self.presets.iter().any(|p| same(&p.name)) || Style::READY.iter().any(|s| same(s.label()))
    }

    fn free_name(&self, name: &str) -> String {
        let more = (2..).map(|n| format!("{name} {n}"));
        std::iter::once(name.to_owned()).chain(more).find(|n| !self.taken(n)).unwrap_or_default()
    }

    /// Changes how a kind is named. A ready-made style stays as it is: a copy, "Plex with IDs - Custom", is changed and used.
    pub fn set_pattern(&mut self, kind: Kind, pattern: &str) {
        self.old_patterns();
        if self.preset().is_none() {
            let base = self.style;
            let name = self.free_name(&format!("{} - Custom", base.label()));
            self.presets.push(Preset { name: name.clone(), base, patterns: BTreeMap::new() });
            self.use_preset(&name);
        }
        let at = self.presets.iter().position(|p| p.name == self.preset);
        if let Some(p) = at.and_then(|i| self.presets.get_mut(i)) {
            if pattern.trim().is_empty() || pattern == p.base.pattern(kind) {
                p.patterns.remove(kind.key());
            } else {
                p.patterns.insert(kind.key().into(), pattern.into());
            }
        }
    }

    fn good_name(&self, name: &str) -> Result<String, String> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            Err("Give it a name".into())
        } else if name.chars().count() > LONGEST {
            Err("That name is too long".into())
        } else if self.taken(&name) {
            Err("There is one with that name".into())
        } else {
            Ok(name)
        }
    }

    /// Keeps the names in use as a new preset, and uses that.
    pub fn save_preset(&mut self, name: &str) -> Result<(), String> {
        let name = self.good_name(name)?;
        self.old_patterns();
        let mut p = self.preset().cloned().unwrap_or(Preset { base: self.style, ..Preset::default() });
        p.name.clone_from(&name);
        self.presets.push(p);
        self.use_preset(&name);
        Ok(())
    }

    pub fn rename_preset(&mut self, name: &str) -> Result<(), String> {
        let old = self.preset.clone();
        let i = self.presets.iter().position(|p| self.style == Style::Custom && p.name == old).ok_or("That isn't your own")?;
        // Its own name in other capitals isn't taken.
        let p = self.presets.remove(i);
        let new = self.good_name(name);
        self.presets.insert(i, Preset { name: new.clone().unwrap_or(old), ..p });
        self.preset = new?;
        Ok(())
    }

    /// Goes back to the style it began as.
    pub fn delete_preset(&mut self) {
        if let Some(base) = self.preset().map(|p| p.base) {
            self.presets.retain(|p| p.name != self.preset);
            self.style = base;
            self.preset.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ready_made_style_is_copied_when_changed() {
        let mut st = Settings { style: Style::Plex, ..Settings::default() };
        st.set_pattern(Kind::Movie, "{title}");
        assert_eq!((st.naming(), st.pattern(Kind::Movie).as_str()), ("Plex with IDs - Custom", "{title}"));
        assert_eq!(st.pattern(Kind::Episode), Style::Plex.pattern(Kind::Episode));
        st.set_pattern(Kind::Movie, "{title} x");
        assert_eq!(st.presets.len(), 1);
        // A second copy doesn't change the first.
        st.style = Style::Plex;
        st.set_pattern(Kind::Movie, "{year}");
        assert_eq!(st.naming(), "Plex with IDs - Custom 2");
        st.use_preset("Plex with IDs - Custom");
        assert_eq!(st.pattern(Kind::Movie), "{title} x");
        assert!(st.save_preset("plex with ids").is_err() && st.save_preset(" ").is_err());
        st.save_preset("Shelf").unwrap();
        st.rename_preset("SHELF").unwrap();
        assert!(st.rename_preset("Plex with IDs - Custom").is_err());
        assert_eq!((st.naming(), st.presets.len()), ("SHELF", 3));
        let kept: Settings = serde_json::from_str(&serde_json::to_string(&st).unwrap()).unwrap();
        assert_eq!(kept.pattern(Kind::Movie), "{title} x");
        st.delete_preset();
        assert_eq!((st.style, st.presets.len()), (Style::Plex, 2));
    }

    #[test]
    fn earlier_patterns_are_kept() {
        let own = BTreeMap::from([("movie".to_owned(), "{title}!".to_owned())]);
        let mut st = Settings { style: Style::Custom, patterns: own, ..Settings::default() };
        assert_eq!(st.pattern(Kind::Movie), "{title}!");
        st.old_patterns();
        assert_eq!((st.naming(), st.pattern(Kind::Movie).as_str()), ("My own patterns", "{title}!"));
    }
}
