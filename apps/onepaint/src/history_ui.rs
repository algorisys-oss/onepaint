//! Undo History (happypaint v0.217.0, `history-panel.tsx`): every kept undo
//! step by name, oldest at the top. The current state is highlighted and the
//! steps after it (the redo branch) are dimmed. Clicking a row goes to that
//! point; each step passed is an ordinary Undo or Redo, so Ctrl+Z and
//! Ctrl+Y walk the same list.

use crate::App;
use egui::Ui;
use onepaint_ui_kit::Tokens;
use onepaint_ui_kit::widgets::{self, StepState};

/// The rows: Start, then each kept step. Row `i` is the state after `i` steps.
pub fn rows(done: &[&str], undone: &[&str]) -> Vec<(String, StepState)> {
    let current = done.len();
    let state = |i: usize| match i.cmp(&current) {
        std::cmp::Ordering::Less => StepState::Done,
        std::cmp::Ordering::Equal => StepState::Current,
        std::cmp::Ordering::Greater => StepState::Undone,
    };
    std::iter::once("Start")
        .chain(done.iter().copied())
        .chain(undone.iter().copied())
        .enumerate()
        .map(|(i, l)| (l.to_string(), state(i)))
        .collect()
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    crate::dock::fit_width(ui, 220.0);
    // An open filter or adjustment owns undo (happypaint history-store).
    let blocked = app.session.filter_active();
    if blocked {
        ui.label(egui::RichText::new("Close the filter to go back in history.").size(12.0).color(t.fg_muted));
    }
    let (done, undone) = app.session.history_labels();
    let (n_done, n_undone) = (done.len(), undone.len());
    let rows = rows(&done, &undone);
    let mut go = None;
    egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.add_enabled_ui(!blocked, |ui| {
            for (i, (label, state)) in rows.iter().enumerate() {
                let r = widgets::step_row(ui, label, *state);
                if *state == StepState::Current && ui.ctx().data(|d| d.get_temp::<(usize, usize)>(ui.id())) != Some((n_done, n_undone)) {
                    r.scroll_to_me(None);
                    ui.ctx().data_mut(|d| d.insert_temp(ui.id(), (n_done, n_undone)));
                }
                if r.clicked() {
                    go = Some(i);
                }
            }
        });
    });
    let steps = if n_done == 1 { "step" } else { "steps" };
    let redo = if n_undone > 0 { format!(" · {n_undone} to redo") } else { String::new() };
    ui.label(egui::RichText::new(format!("{n_done} {steps}{redo}")).size(11.5).color(t.fg_faint));
    if let Some(i) = go
        && let Err(e) = app.session.go_to_history_step(i)
    {
        let now = ui.ctx().input(|i| i.time);
        app.notify(e.to_string(), now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_mark_the_current_state_and_dim_the_redo_branch() {
        let r = rows(&["Brush stroke", "Fill"], &["New layer"]);
        let want =
            [("Start", StepState::Done), ("Brush stroke", StepState::Done), ("Fill", StepState::Current), ("New layer", StepState::Undone)];
        assert_eq!(r, want.map(|(l, s)| (l.to_string(), s)));
        assert_eq!(rows(&[], &["A"])[0].1, StepState::Current, "back at Start");
    }
}
