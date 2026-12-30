//! The vector subsystem's pure geometry (spec 66; happypaint
//! `engine/vector/`): the shape tree, gradients and the Canvas-2D-equivalent
//! renderer, Pathfinder, offsets and the curve refit. No egui, no wgpu.

pub mod blend;
pub mod blob_brush;
pub mod centerline_trace;
pub mod compound;
pub mod connector_jumps;
pub mod connectors;
pub mod cut;
pub mod duplicate_tree;
pub mod edit;
pub mod elbow;
pub mod gradient;
pub mod image_trace;
pub mod join;
pub mod lasso_select;
pub mod merge;
pub mod offset;
pub mod path_brushes;
pub mod pathfinder;
pub mod pencil;
pub mod points;
pub mod recolor;
pub mod refit;
pub mod render;
pub mod repeat;
pub mod select;
pub mod select_same;
pub mod shadow;
pub mod shape_extra;
pub mod shape_fields;
pub mod simplify;
pub mod snap;
pub mod style;
pub mod svg_export;
pub mod svg_import;
pub mod swatches;
pub mod symbols;
pub mod transform_again;
pub mod transform_each;
pub mod transform_tools;
pub mod tree;
pub mod widths;

pub use onepaint_stroke::bezier::{PathSpec, Pt};
