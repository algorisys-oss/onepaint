//! Names for undo steps (happypaint v0.217.0, Undo History): every step says
//! what made it ("Brush stroke", "Fill", "Merge down", "Transform").

use crate::{Command, Tool};
use std::fmt::Write;

/// Collects a command's variant name from its `Debug` output and stops at
/// the first character past it, so a large payload is never formatted.
struct Ident(String);

impl Write for Ident {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        for c in s.chars() {
            if c.is_ascii_alphanumeric() {
                self.0.push(c);
            } else {
                return Err(std::fmt::Error);
            }
        }
        Ok(())
    }
}

/// `MergeDown` → "Merge down".
fn sentence(ident: &str) -> String {
    let mut out = String::new();
    for (i, c) in ident.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push(' ');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The name of the step a command makes.
pub(crate) fn command_label(cmd: &Command) -> String {
    // happypaint's names where it has one (paint-engine.ts `pushHistory`
    // labels), so both apps' Undo History read the same.
    let named = match cmd {
        Command::AddLayer => "New layer",
        Command::AddGroup | Command::GroupLayer { .. } => "Group layer",
        Command::GroupLayers { .. } => "Group layers",
        Command::DeleteLayer { .. } => "Delete layer",
        Command::DuplicateLayer { .. } => "Duplicate layer",
        Command::MoveLayer { .. } => "Reorder layer",
        Command::SetLayerProps { .. } | Command::SetColorLabel { .. } => "Layer properties",
        Command::BakeStyles { .. } => "Bake layer style",
        Command::ApplyGlobalLight { .. } => "Global light",
        Command::SaveSelection { .. } => "Save selection",
        Command::DeleteSavedSelection { .. } => "Delete saved selection",
        Command::RasterizePath { .. } => "Rasterize paths",
        Command::CreateVectorLayer { .. } => "New vector layer",
        Command::SetPathObjects { .. } => "Edit shapes",
        Command::SetSymbolLibrary { .. } => "Symbols",
        Command::SetGlobalSwatches { .. } => "Swatches",
        Command::SetArtBrushes { .. } => "Vector brushes",
        Command::TraceToLayer { .. } => "Image Trace",
        Command::ImportVectorLayer { .. } => "Import SVG",
        Command::CreateOutlines { .. } => "Create outlines",
        Command::SetArtboards { .. } => "Artboards",
        Command::MaskFromPath => "Mask from paths",
        Command::AddPathObject { .. } | Command::DrawPath { .. } | Command::UpdatePathObject { .. } | Command::CreatePathLayer { .. } => {
            "Edit paths"
        }
        Command::SetSmartFilters { .. } | Command::AddSmartFilter { .. } => "Smart filters",
        Command::BakeSmartFilters { .. } => "Bake smart filters",
        Command::Fill { .. } | Command::WashFill { .. } | Command::FillSelection | Command::FillLayerSolid { .. } => "Fill",
        Command::FillShape { erase: true, .. } => "Lasso erase",
        Command::SetConnectorLabel { .. } => "Connector label",
        Command::ToneFill { .. } => "Tone fill",
        Command::ClearSelected => "Clear",
        Command::CommitTransform => "Transform",
        Command::AlignLayers { .. } => "Align",
        Command::LayerViaCopy { .. } => "Paste",
        Command::ResizeCanvas { .. } => "Canvas size",
        Command::ScaleImage { .. } => "Image size",
        Command::CommitFilter => "Filter",
        Command::AddAdjustmentLayer { .. } => "New adjustment layer",
        Command::SetAdjustment { .. } => "Adjustment settings",
        Command::AddMask | Command::AddRevealMask => "Add mask",
        Command::DeleteMask { .. } => "Delete mask",
        Command::SetMaskEnabled { .. } => "Toggle mask",
        Command::AddText { .. } | Command::UpdateText { .. } => "Edit text",
        Command::RasterizeText { .. } => "Rasterize text",
        Command::CreatePanelGrid { .. } => "Panel grid",
        Command::CreatePanel { .. } => "New panel",
        Command::SplitPanel { .. } => "Split panel",
        Command::SetPanelOutline { .. } => "Panel outline",
        Command::EditGuideLines { .. } | Command::CommitGuideLines => "Guides",
        Command::DryWet => "Wet paint",
        _ => "",
    };
    if !named.is_empty() {
        return named.to_string();
    }
    let mut id = Ident(String::new());
    let _ = write!(id, "{cmd:?}");
    let name = id.0.strip_prefix("Set").filter(|r| !r.is_empty()).unwrap_or(&id.0).to_string();
    sentence(&name)
}

/// The name of a painted stroke's step.
pub(crate) fn stroke_label(tool: Tool) -> &'static str {
    match tool {
        Tool::Eraser => "Eraser",
        Tool::Smudge => "Smudge",
        Tool::Mixer => "Mixer brush",
        Tool::Liquify => "Liquify",
        _ => "Brush stroke",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_name_their_steps() {
        assert_eq!(command_label(&Command::MergeDown { id: "x".into() }), "Merge down");
        assert_eq!(command_label(&Command::AddLayer), "New layer");
        assert_eq!(command_label(&Command::FlattenImage), "Flatten image");
        assert_eq!(command_label(&Command::FillSelection), "Fill");
        assert_eq!(command_label(&Command::ResizeCanvas { width: 1, height: 1, dx: 0, dy: 0 }), "Canvas size");
        assert_eq!(sentence("ConvertToTracks"), "Convert to tracks");
    }
}
