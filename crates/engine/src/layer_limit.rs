//! The free layer limit (happypaint `canAddLayers` / `layerRoom`): with a
//! limit set, commands that add layers past it fail with
//! [`EngineError::LayerLimit`] and raise [`Event::LayerLimit`], so the host
//! can say why whichever way the command came. Groups don't count.

use super::*;

/// Layers (not groups) in `nodes`.
pub fn layer_count(nodes: &[Node]) -> usize {
    nodes
        .iter()
        .map(|n| match n {
            Node::Layer(_) => 1,
            Node::Group(g) => layer_count(&g.children),
        })
        .sum()
}

impl Session {
    /// Hold drawings to `limit` layers (`None`: no limit). Drawings already
    /// past it open and edit as they are; they just can't grow.
    pub fn set_layer_limit(&mut self, limit: Option<usize>) {
        self.layer_limit = limit;
    }

    pub fn layer_limit(&self) -> Option<usize> {
        self.layer_limit
    }

    /// Layers `cmd` would add.
    fn layers_added(&self, cmd: &Command) -> usize {
        match cmd {
            Command::AddLayer
            | Command::ToneFill { .. }
            | Command::AddAdjustmentLayer { .. }
            | Command::LayerViaCopy { .. }
            | Command::CreateVectorLayer { .. }
            | Command::CreatePathLayer { .. }
            | Command::ImportVectorLayer { .. } => 1,
            Command::DrawPath { .. } => usize::from(!self.is_path_layer(&self.active)),
            Command::AddText { .. } => usize::from(!self.is_text_layer(&self.active)),
            Command::CreateOutlines { indices, .. } => usize::from(indices.is_some()),
            Command::DuplicateLayer { id } => self.doc.find(id).map_or(0, |n| layer_count(std::slice::from_ref(n))),
            Command::CreatePanel { border, .. } => self.layers_per_panel(*border),
            Command::SplitPanel { id, .. } => self.layers_per_panel(self.panel(id).map_or(0.0, |p| p.border())),
            Command::CreatePanelGrid { rows, cols, border, .. } => (*rows * *cols) as usize * self.layers_per_panel(*border),
            _ => 0,
        }
    }

    /// Room for `adding` more layers; otherwise the event and the error.
    pub(crate) fn layer_room(&mut self, adding: usize) -> Result<(), EngineError> {
        let Some(limit) = self.layer_limit else { return Ok(()) };
        if adding == 0 || layer_count(&self.doc.root) + adding <= limit {
            return Ok(());
        }
        self.events.push(Event::LayerLimit);
        Err(EngineError::LayerLimit(limit))
    }

    pub(crate) fn check_layer_room(&mut self, cmd: &Command) -> Result<(), EngineError> {
        let adding = self.layers_added(cmd);
        self.layer_room(adding)
    }
}
