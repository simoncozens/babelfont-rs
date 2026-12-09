use fontdrasil::coords::DesignLocation;
use indexmap::IndexMap;
use smol_str::SmolStr;
use typeshare::typeshare;

use crate::{
    common::{CustomOTValues, FormatSpecific},
    guide::Guide,
    i18ndictionary::I18NDictionary,
    serde_helpers::{default_true, is_true},
    LayerType, MetricType,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[typeshare]
#[cfg_attr(feature = "reactive", derive(reactive_stores::Store))]
/// A master/source font in a design space
pub struct Master {
    /// Name of the master
    pub name: I18NDictionary,
    /// Unique identifier for the master (usually a UUID)
    pub id: String,
    #[serde(
        default,
        serialize_with = "crate::serde_helpers::design_location_to_map",
        deserialize_with = "crate::serde_helpers::design_location_from_map"
    )]
    #[typeshare(python(type = "Dict[str, float]"))]
    #[typeshare(typescript(type = "import('@simoncozens/fonttypes').DesignspaceLocation"))]
    /// Location of the master in design space coordinates
    pub location: DesignLocation,
    /// Whether or not the master is active
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub active: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    /// Global guidelines associated with the master
    pub guides: Vec<Guide>,

    /// Master-specific metrics
    #[typeshare(serialized_as = "HashMap<String, i32>")]
    pub metrics: IndexMap<MetricType, i32>,
    /// Kerning for this master.
    ///
    /// (Kerning pairs are (left glyph name, right glyph name) -> value)
    /// Groups are represented as `@<groupname>`; whether they are first or second
    /// groups is determined by position in the tuple.
    #[serde(
        serialize_with = "crate::serde_helpers::kerning_map",
        deserialize_with = "crate::serde_helpers::kerning_unmap"
    )]
    #[typeshare(typescript(type = "Map<[string, string], number>"))]
    #[typeshare(python(type = "Dict[Tuple[str, str], int]"))]
    pub kerning: IndexMap<(SmolStr, SmolStr), i16>,
    /// Custom OpenType values for this master
    #[serde(default, skip_serializing_if = "CustomOTValues::is_empty")]
    pub custom_ot_values: CustomOTValues,
    /// Format-specific data
    #[serde(default, skip_serializing_if = "FormatSpecific::is_empty")]
    #[typeshare(python(type = "Dict[str, Any]"))]
    #[typeshare(typescript(type = "Record<string, any>"))]
    pub format_specific: FormatSpecific,
}

impl Master {
    /// Create a new Master with the given name, id, and location
    pub fn new<T, U>(name: T, id: U, location: DesignLocation) -> Self
    where
        T: Into<I18NDictionary>,
        U: Into<String>,
    {
        Master {
            name: name.into(),
            id: id.into(),
            location,
            guides: Default::default(),
            metrics: Default::default(),
            kerning: Default::default(),
            custom_ot_values: Default::default(),
            format_specific: FormatSpecific::default(),
            active: true,
        }
    }

    /// Check if this master is sparse in the given font (i.e., if any exported
    /// glyphs lack a layer for this master)
    ///
    /// Unexported glyphs are ignored: they are not compiled, so a missing layer
    /// for one of them does not stop the master taking part in interpolation or
    /// holding kerning.
    pub fn is_sparse(&self, font: &crate::Font) -> bool {
        for glyph in font.glyphs.iter().filter(|glyph| glyph.exported) {
            let has_layer = glyph
                .layers
                .iter()
                .any(|layer| layer.master == LayerType::DefaultForMaster(self.id.clone()));
            if !has_layer {
                return true;
            }
        }
        false
    }

    /// The ascender and descender Glyphs uses as the reference for a layer's
    /// vertical origin: the OS/2 typo metrics where the master states them, else
    /// the hhea ones. `None` if neither is present.
    pub fn vertical_metric_extents(&self) -> Option<(f64, f64)> {
        let metric = |typo: MetricType, fallback: MetricType| {
            self.metrics
                .get(&typo)
                .or_else(|| self.metrics.get(&fallback))
                .map(|&value| value as f64)
        };
        let ascender = metric(MetricType::TypoAscender, MetricType::Ascender)?;
        let descender = metric(MetricType::TypoDescender, MetricType::Descender)?;
        Some((ascender, descender))
    }

    // get glyph layer?
    // normalized location?
}

#[cfg(feature = "fontra")]
mod fontra {
    use super::*;
    use crate::convertors::fontra;

    impl From<&Master> for fontra::Source {
        fn from(val: &Master) -> Self {
            fontra::Source {
                name: val.id.clone(),
                is_sparse: false,
                // Location really ought to use axis *name*
                location: val
                    .location
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_f64()))
                    .collect(),
                line_metrics_horizontal_layout: HashMap::new(),
                line_metrics_vertical_layout: HashMap::new(),
                italic_angle: 0.0,
                guidelines: val
                    .guides
                    .iter()
                    .map(|g| g.into())
                    .collect::<Vec<fontra::Guideline>>(),
                custom_data: HashMap::new(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::{Font, Glyph, Layer};

    fn font_with_one_master() -> (Font, Master) {
        let mut font = Font::default();
        let master = Master::new("Regular", "master0", DesignLocation::new());
        font.masters.push(master.clone());
        (font, master)
    }

    fn glyph_with_default_layer(name: &str, exported: bool) -> Glyph {
        let mut layer = Layer::new(500.0);
        layer.master = LayerType::DefaultForMaster("master0".into());
        Glyph {
            name: name.into(),
            layers: vec![layer],
            exported,
            ..Default::default()
        }
    }

    #[test]
    fn unexported_glyphs_do_not_make_a_master_sparse() {
        let (mut font, master) = font_with_one_master();
        font.glyphs
            .push(glyph_with_default_layer("A", /* exported */ true));
        // An unexported glyph which exists only to be referenced by layout
        // does not need a layer in every master.
        font.glyphs.push(Glyph {
            name: "hidden".into(),
            exported: false,
            ..Default::default()
        });
        assert!(!master.is_sparse(&font));
    }

    #[test]
    fn exported_glyph_without_a_layer_makes_a_master_sparse() {
        let (mut font, master) = font_with_one_master();
        font.glyphs
            .push(glyph_with_default_layer("A", /* exported */ true));
        font.glyphs.push(Glyph {
            name: "B".into(),
            exported: true,
            ..Default::default()
        });
        assert!(master.is_sparse(&font));
    }
}
