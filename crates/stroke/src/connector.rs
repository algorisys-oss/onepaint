//! What a file stores for connectors (happypaint v0.254.0 and v0.255.0):
//! the link itself, its label, and the glue points of a shape. The routing
//! is in `onepaint_vector::connectors`.

use serde::{Deserialize, Serialize};

use crate::bezier::Extra;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectorRoute {
    Straight,
    #[default]
    Elbow,
    Curved,
}

impl ConnectorRoute {
    pub const ALL: [Self; 3] = [Self::Straight, Self::Elbow, Self::Curved];

    pub fn label(self) -> &'static str {
        match self {
            Self::Straight => "Straight",
            Self::Elbow => "Elbow",
            Self::Curved => "Curved",
        }
    }
}

/// Where an end sits: on shape `id`'s outline, in subpath `sub`, on segment
/// `seg` (from anchor `seg` to the next) at the segment's parameter `t`. It
/// so follows anything done to the shape.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConnectorEnd {
    pub id: String,
    pub sub: usize,
    pub seg: usize,
    pub t: f64,
}

/// A connector's label. Its text is drawn by a shape of its own on the layer
/// (`PathSpec::label_for`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConnectorLabel {
    pub text: String,
    /// Along the route by length: 0 its start, 1 its end.
    pub at: f64,
    /// Document px.
    pub size: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConnectorSpec {
    pub route: ConnectorRoute,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<ConnectorEnd>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<ConnectorEnd>,
    /// Elbow corners' radius, document px (absent = square corners).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// A small arc where this connector crosses one below it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub jumps: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<ConnectorLabel>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// A place on a shape's outline the user added for connectors to attach.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GluePoint {
    pub sub: usize,
    pub seg: usize,
    pub t: f64,
}
