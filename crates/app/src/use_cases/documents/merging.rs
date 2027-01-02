//! Putting a whole text that somebody made elsewhere onto what a document says now.

use yw_domain::document::{Document, DocumentPath};

use super::content::{Content, Made, Since, whole_text};
use super::desk::{Desk, Hand};
use super::finding::latest_text;
use super::meaning::Meant;
use crate::error::AppError;
use crate::records::VersionContent;
use crate::work::Work;

/// A whole text that somebody made of another one.
pub(super) struct Whole {
    /// The one that they made it of.
    pub(super) base: String,
    /// Where the document lay then.
    pub(super) was: DocumentPath,
    pub(super) sent: Content,
    /// Whether most of the text may go.
    pub(super) accepts_loss: bool,
}

impl Desk {
    /// Works out what the document comes to with the text, and what the links in it were found to mean.
    ///
    /// # Errors
    /// [`DocumentRefused::AllLost`](crate::error::DocumentRefused::AllLost) and
    /// [`DocumentRefused::TextLost`](crate::error::DocumentRefused::TextLost) when too little is left of the base;
    /// [`DocumentRefused::TooLarge`](crate::error::DocumentRefused::TooLarge) when it comes to too much.
    pub(super) async fn put_onto(
        &self,
        mut work: Work,
        hand: Hand<'_>,
        document: &Document,
        whole: Whole,
    ) -> Result<(Made, Meant), AppError> {
        let Whole {
            base,
            was,
            sent,
            accepts_loss,
        } = whole;
        let current = latest_text(&mut work, document).await?;
        drop(work);
        let mut texts = vec![base.clone(), current.clone()];
        if let VersionContent::Text(sent) = &sent.holds {
            texts.push(sent.clone());
        }
        let paths = [&was, &document.path];
        let meant = self.meant(hand, texts, &paths).await?;
        let since = Since::new(current, paths.map(DocumentPath::clone), meant.directory());
        let made = move || whole_text(&base, Some(&since), sent, accepts_loss);
        Ok((self.aside(made).await??, meant))
    }
}
