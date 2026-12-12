//! Workspaces (happypaint v0.216.0, `state/workspace-modes.ts` and
//! `workspace-store.ts`): a named arrangement of the chrome. **Paint** is
//! the default layout; **Pro** is Krita-style, with Navigator, Colour,
//! Brushes, Layers and Undo History docked right, and Size and Opacity in
//! the options row instead of the side sliders.
//!
//! Each workspace keeps its own panel layout: a switch saves the live layout
//! under the workspace being left and restores the next one's (its default
//! on a first visit). The live layout stays in `layout.json`, so nothing
//! that reads the dock knows workspaces exist. Saved in `workspaces.json`
//! beside it, never in a drawing.

use crate::layout::{DockSide, Layout, PanelId, Placement};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Workspace {
    #[default]
    Paint,
    Pro,
}

/// Pro's right dock width (`PRO_DOCK_W`).
pub const PRO_DOCK_W: f32 = 320.0;

impl Workspace {
    pub const ALL: [Workspace; 2] = [Workspace::Paint, Workspace::Pro];

    pub fn label(self) -> &'static str {
        match self {
            Workspace::Paint => "Paint",
            Workspace::Pro => "Pro",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Workspace::Paint => "Procreate-style: floating panels, side sliders, the canvas first",
            Workspace::Pro => {
                "Krita-style: docked navigator, colour, brushes, layers and undo history; Size and Opacity in the options bar"
            }
        }
    }

    /// The layout on a first visit, built from the default layout.
    pub fn layout(self, d: Layout) -> Layout {
        match self {
            Workspace::Paint => d,
            Workspace::Pro => {
                let mut l = d;
                let right = [PanelId::Navigator, PanelId::Color, PanelId::Brush, PanelId::Layers, PanelId::History, PanelId::Properties];
                for p in right {
                    l.placements.insert(p, Placement::Dock { side: DockSide::Right });
                }
                l.order = [Vec::new(), right.to_vec()];
                for (p, w) in [
                    (PanelId::Navigator, 0.9),
                    (PanelId::Color, 1.0),
                    (PanelId::Brush, 1.4),
                    (PanelId::Layers, 1.1),
                    (PanelId::History, 0.8),
                ] {
                    l.weights.insert(p, w);
                }
                // Five open sections squeeze Colour and Layers at 1400 × 900:
                // the two dockers start folded to their titles.
                l.collapsed.insert(PanelId::Navigator, true);
                l.collapsed.insert(PanelId::History, true);
                for p in &right[..5] {
                    l.open.insert(*p, true);
                }
                l.width[DockSide::Right.i()] = PRO_DOCK_W;
                l.tools_dock = Some(DockSide::Left);
                l
            }
        }
    }

    /// Size and Opacity move to the options row, so the side sliders go.
    pub fn hides_side_sliders(self) -> bool {
        self == Workspace::Pro
    }

    /// Size/Opacity and the transform fields in the options row.
    pub fn options_extras(self) -> bool {
        self == Workspace::Pro
    }

    /// Tighter header rows and panel titles.
    pub fn dense(self) -> bool {
        self == Workspace::Pro
    }

    /// Narrower windows can't fit it.
    pub fn min_width(self) -> Option<f32> {
        match self {
            Workspace::Paint => None,
            Workspace::Pro => Some(1024.0),
        }
    }

    /// Why it can't be used at `width`, or `None` when it can.
    pub fn unavailable(self, width: f32) -> Option<String> {
        self.min_width().filter(|m| width < *m).map(|m| format!("Needs a window at least {m:.0} px wide"))
    }
}

/// The active workspace and every workspace's saved layout.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspaces {
    pub active: Workspace,
    #[serde(deserialize_with = "lenient_layouts")]
    layouts: BTreeMap<Workspace, Layout>,
    /// The workspace the window got too narrow for, to return to when it
    /// widens (unless the user switched by hand meanwhile).
    #[serde(skip)]
    suspended: Option<Workspace>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

/// Keep the layouts this build can read; drop the rest.
fn lenient_layouts<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<Workspace, Layout>, D::Error> {
    let raw = BTreeMap::<String, serde_json::Value>::deserialize(d)?;
    let mut out = BTreeMap::new();
    for (k, v) in raw {
        let id = serde_json::from_value::<Workspace>(serde_json::Value::String(k));
        if let (Ok(id), Ok(bytes)) = (id, serde_json::to_vec(&v)) {
            out.insert(id, Layout::parse(&bytes));
        }
    }
    Ok(out)
}

pub fn default_path() -> Option<PathBuf> {
    crate::settings::default_path().map(|p| p.with_file_name("workspaces.json"))
}

impl Workspaces {
    pub fn load(path: Option<PathBuf>) -> Self {
        let mut w: Workspaces =
            path.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        w.path = path;
        w
    }

    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }

    fn switch_to(&mut self, id: Workspace, live: &mut Layout) {
        if id == self.active {
            return;
        }
        let path = live.path.take();
        let next = self.layouts.remove(&id).unwrap_or_else(|| id.layout(Layout::default()));
        self.layouts.insert(self.active, std::mem::replace(live, next));
        live.path = path;
        self.active = id;
        live.save();
        self.save();
    }

    /// Switch by hand. `Err` says why it can't (the window is too narrow).
    /// Switching to the active one does nothing (it is not a reset).
    pub fn set(&mut self, id: Workspace, live: &mut Layout, width: f32) -> Result<(), String> {
        if let Some(why) = id.unavailable(width) {
            return Err(why);
        }
        // A hand-picked workspace wins over an automatic return.
        self.suspended = None;
        self.switch_to(id, live);
        Ok(())
    }

    /// The active workspace's layout back to its default (View ▸ Reset
    /// panel layout); the others keep theirs.
    pub fn reset(&mut self, live: &mut Layout) {
        let path = live.path.take();
        *live = self.active.layout(Layout::default());
        live.path = path;
        self.layouts.remove(&self.active);
        live.save();
        self.save();
    }

    /// Keep the workspace usable at `width`: fall back to Paint when the
    /// active one no longer fits, and go back when the window widens again.
    /// Returns a notice to show.
    pub fn fit(&mut self, width: f32, live: &mut Layout) -> Option<String> {
        let active = self.active;
        if active.unavailable(width).is_some() {
            self.suspended = Some(active);
            self.switch_to(Workspace::Paint, live);
            return Some(format!("{} workspace needs a wider window — switched to {}", active.label(), self.active.label()));
        }
        if let Some(back) = self.suspended
            && back.unavailable(width).is_none()
        {
            self.suspended = None;
            self.switch_to(back, live);
            return Some(format!("Back to the {} workspace", back.label()));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pro_docks_the_krita_panels_right() {
        let l = Workspace::Pro.layout(Layout::default());
        assert_eq!(
            l.order[1],
            [PanelId::Navigator, PanelId::Color, PanelId::Brush, PanelId::Layers, PanelId::History, PanelId::Properties]
        );
        assert_eq!(l.width[1], PRO_DOCK_W);
        assert!(l.is_open(PanelId::History) && !l.is_open(PanelId::Properties));
        assert_eq!(l.collapsed.get(&PanelId::Navigator), Some(&true));
        assert_eq!(Workspace::Paint.layout(Layout::default()).order, Layout::default().order);
    }

    #[test]
    fn each_workspace_keeps_its_own_layout() {
        let mut w = Workspaces::default();
        let mut live = Layout::default();
        live.width[1] = 410.0; // the user's Paint arrangement
        w.set(Workspace::Pro, &mut live, 1400.0).unwrap();
        assert_eq!(live.width[1], PRO_DOCK_W, "Pro's default on a first visit");
        live.width[1] = 360.0; // rearranged in Pro
        w.set(Workspace::Paint, &mut live, 1400.0).unwrap();
        assert_eq!(live.width[1], 410.0, "Paint comes back as it was left");
        w.set(Workspace::Pro, &mut live, 1400.0).unwrap();
        assert_eq!(live.width[1], 360.0, "and so does Pro");
        // Reset touches only the active workspace.
        w.reset(&mut live);
        assert_eq!(live.width[1], PRO_DOCK_W);
        w.set(Workspace::Paint, &mut live, 1400.0).unwrap();
        assert_eq!(live.width[1], 410.0);
    }

    #[test]
    fn narrow_windows_fall_back_to_paint_and_return() {
        let mut w = Workspaces::default();
        let mut live = Layout::default();
        assert_eq!(w.set(Workspace::Pro, &mut live, 900.0), Err("Needs a window at least 1024 px wide".into()));
        w.set(Workspace::Pro, &mut live, 1400.0).unwrap();
        assert!(w.fit(1000.0, &mut live).is_some());
        assert_eq!(w.active, Workspace::Paint);
        assert!(w.fit(1000.0, &mut live).is_none(), "once");
        assert!(w.fit(1300.0, &mut live).is_some());
        assert_eq!(w.active, Workspace::Pro, "back when it widens");
        // A switch by hand in between cancels the return.
        w.fit(1000.0, &mut live);
        w.set(Workspace::Paint, &mut live, 1000.0).unwrap();
        assert!(w.fit(1300.0, &mut live).is_none());
        assert_eq!(w.active, Workspace::Paint);
    }

    #[test]
    fn a_damaged_file_starts_at_paint() {
        let w: Workspaces = serde_json::from_str(r#"{"active":"krita","layouts":{"pro":{"width":[200,300]},"zz":{}}}"#).unwrap_or_default();
        assert_eq!(w.active, Workspace::Paint);
        let w: Workspaces = serde_json::from_str(r#"{"active":"pro","layouts":{"pro":{},"zz":{}}}"#).unwrap();
        assert_eq!(w.active, Workspace::Pro);
        assert_eq!(w.layouts.len(), 1);
    }
}
