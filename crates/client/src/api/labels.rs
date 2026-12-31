//! The labels a project's members mark its items with.

use serde::{Deserialize, Serialize};

use yw_domain::colour::Colour;
use yw_domain::label::LabelName;

/// `GET /v1/labels`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Labels {
    /// The project's labels, by name.
    pub labels: Vec<ProjectLabel>,
}

/// A label of the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectLabel {
    /// What it is known by.
    pub name: LabelName,
    /// Its colour.
    pub colour: Colour,
    /// How many items have it, whatever stage they are at.
    pub items: u64,
}

/// `PUT /v1/labels`: a new label, or what a label of the project becomes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SaveLabelRequest {
    /// The name it has from now on.
    pub name: LabelName,
    /// Its colour; `None` leaves a label the one it has, and makes a new one gray.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<Colour>,
    /// The label it takes the place of; `None` for a new one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instead_of: Option<LabelName>,
}

/// The answer of `DELETE /v1/labels`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelDeleted {
    /// How many items it was taken off.
    pub items: u64,
}
