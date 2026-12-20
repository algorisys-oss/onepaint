//! Which features need a licence (happypaint `state/features.ts`).
//!
//! Opening, viewing, saving and exporting are never gated; only creating
//! and editing with a licensed feature are. A development build has every
//! feature unless it is asked to act unlicensed.

/// How a feature is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Always there.
    Free,
    /// There with a licence (or in a development build).
    Licence,
    /// Not there at all, and nothing says why.
    Off,
}

macro_rules! features {
    ($( $v:ident = $id:literal, $label:literal, $tier:ident; )*) => {
        /// A gated (or free) feature.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Feature { $( $v, )* }

        impl Feature {
            pub const ALL: &[Feature] = &[ $( Feature::$v, )* ];

            /// happypaint's id.
            pub fn id(self) -> &'static str {
                match self { $( Feature::$v => $id, )* }
            }

            /// The name the locked prompt uses.
            pub fn label(self) -> &'static str {
                match self { $( Feature::$v => $label, )* }
            }

            pub fn tier(self) -> Tier {
                match self { $( Feature::$v => Tier::$tier, )* }
            }
        }
    };
}

features! {
    Text = "text", "Text", Free;
    Pen = "pen", "The Pen tool", Free;
    VectorLayers = "vector-layers", "Vector layers", Licence;
    VectorShapes = "vector-shapes", "Vector shapes", Licence;
    VectorSelect = "vector-select", "Select Shape", Licence;
    VectorGradients = "vector-gradients", "Shape gradients", Licence;
    VectorPathfinder = "vector-pathfinder", "Pathfinder and Shape Builder", Licence;
    VectorPathOps = "vector-path-ops", "Offset Path and Outline Stroke", Licence;
    VectorSymbols = "vector-symbols", "Symbols", Licence;
    VectorSwatches = "vector-swatches", "Global swatches", Licence;
    VectorAppearance = "vector-appearance", "Appearance (several fills and strokes per shape, live effects)", Licence;
    TextOutlines = "text-outlines", "Create outlines", Licence;
    TypeOnPath = "type-on-path", "Type on a path", Licence;
    Artboards = "artboards", "Artboards", Licence;
    SvgImport = "svg-import", "SVG import as vector shapes", Licence;
    SvgExport = "svg-export", "SVG and artboard export", Free;
}

/// Layers a drawing may have without a licence (groups don't count).
pub const FREE_LAYERS: usize = 10;

/// Who is asking: a licence, and a development build.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub licensed: bool,
    pub dev: bool,
}

impl Access {
    /// Is `f` available? (`featureEnabled`)
    pub fn enabled(self, f: Feature) -> bool {
        match f.tier() {
            Tier::Free => true,
            Tier::Off => false,
            Tier::Licence => self.licensed || self.dev,
        }
    }

    /// Is `f` held back for want of a licence? (`featureLocked`)
    pub fn locked(self, f: Feature) -> bool {
        f.tier() == Tier::Licence && !self.enabled(f)
    }

    /// The layer limit in force, if any.
    pub fn layer_limit(self) -> Option<usize> {
        (!(self.licensed || self.dev)).then_some(FREE_LAYERS)
    }
}

/// Room for `adding` layers in a drawing of `current` under `limit`.
pub fn layer_room(limit: Option<usize>, current: usize, adding: usize) -> bool {
    limit.is_none_or(|n| current + adding <= n)
}

/// The locked prompt's text.
pub fn locked_text(f: Feature) -> String {
    format!("{} needs a onepaint licence.", f.label())
}

/// The layer limit's text.
pub fn limit_text() -> String {
    format!("Without a licence a drawing can have {FREE_LAYERS} layers.")
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: Access = Access { licensed: false, dev: false };

    #[test]
    fn text_and_the_pen_stay_free_the_vector_tools_need_a_licence() {
        for f in [Feature::Text, Feature::Pen, Feature::SvgExport] {
            assert_eq!(f.tier(), Tier::Free, "{}", f.id());
        }
        for f in [Feature::VectorLayers, Feature::VectorSelect, Feature::Artboards, Feature::VectorSymbols, Feature::TypeOnPath] {
            assert_eq!(f.tier(), Tier::Licence, "{}", f.id());
        }
    }

    #[test]
    fn without_a_licence_a_licensed_feature_is_locked_and_says_why() {
        assert!(FREE.locked(Feature::VectorSelect));
        assert!(!FREE.enabled(Feature::VectorSelect));
        assert!(!FREE.locked(Feature::Text));
        assert_eq!(locked_text(Feature::VectorSelect), "Select Shape needs a onepaint licence.");
    }

    #[test]
    fn a_licence_or_a_dev_build_unlocks() {
        for a in [Access { licensed: true, dev: false }, Access { licensed: false, dev: true }] {
            assert!(Feature::ALL.iter().all(|&f| a.enabled(f)));
            assert_eq!(a.layer_limit(), None);
        }
    }

    #[test]
    fn the_layer_limit_stops_adding_past_it() {
        let n = FREE_LAYERS;
        let limit = FREE.layer_limit();
        assert!(layer_room(limit, n - 1, 1));
        assert!(!layer_room(limit, n, 1));
        assert!(!layer_room(limit, n - 1, 2));
        assert!(layer_room(None, 500, 3));
    }

    #[test]
    fn ids_are_unique() {
        let ids: std::collections::HashSet<_> = Feature::ALL.iter().map(|f| f.id()).collect();
        assert_eq!(ids.len(), Feature::ALL.len());
    }
}
