//! The project's labels as JSON.

use serde::Serialize;

use yw_app::records::KeptLabel;
use yw_domain::colour::Colour;
use yw_domain::label::LabelName;

/// A label of the project.
#[derive(Debug, Serialize)]
pub struct LabelView {
    /// What it is known by.
    pub name: LabelName,
    /// Its colour.
    pub colour: Colour,
    /// How many items have it, whatever stage they are at.
    pub items: u64,
}

impl LabelView {
    /// The view of a label.
    pub fn of(kept: KeptLabel) -> Self {
        Self {
            name: kept.label.name,
            colour: kept.label.colour,
            items: kept.items,
        }
    }
}
