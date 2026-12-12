//! Legends assembled from public metadata and ordinary scene objects.

use super::{
    Color, Component, Group, Handle, Model2d, NodeId, Object, Path,
    Size, Text, TextStyle,
};
use scenery_2d::Insert;
use std::sync::Arc;

/// A named line sample, reusable by generated and manually authored legends.
#[derive(Clone, Debug)]
pub struct LegendEntry {
    /// The displayed label; it is not the series' identity.
    pub name: Arc<str>,
    /// The sample's colour.
    pub color: Color,
    /// The sample's line width in canvas units.
    pub width: f64,
}
impl LegendEntry {
    /// A named sample matching a line's colour and width.
    ///
    /// # Panics
    /// If width is negative or nonfinite.
    #[track_caller]
    pub fn line(
        name: impl Into<Arc<str>>,
        color: Color,
        width: f64,
    ) -> Self {
        assert!(
            width.is_finite() && width >= 0.0,
            "legend line width must be finite and nonnegative"
        );
        Self {
            name: name.into(),
            color,
            width,
        }
    }
}

/// A vertical legend with configurable text and sample layout.
///
/// Pass it to `LineChart::legend` to derive entries from named series, or
/// populate `entries` and insert it as an independent scene component.
#[derive(Debug)]
#[must_use = "a legend is drawn after it is added to a chart or scene"]
pub struct Legend<M: Model2d = scenery_2d::World> {
    root: Object<Group, M>,
    pub(super) entries: Vec<LegendEntry>,
    labels: TextStyle<M>,
    sample: Size,
    gap: f64,
}
impl<M: Model2d> Default for Legend<M> {
    fn default() -> Self {
        Self::new()
    }
}
impl<M: Model2d> Legend<M> {
    /// An empty vertical legend with 16-unit text and 28-by-20 sample cells.
    pub fn new() -> Self {
        Self {
            root: Group::new(),
            entries: Vec::new(),
            labels: TextStyle::new().font_size(16.0),
            sample: Size::new(28.0, 20.0),
            gap: 12.0,
        }
    }
    /// Append explicit entries; unnamed series are omitted when inserted.
    pub fn entries(
        mut self,
        entries: impl IntoIterator<Item = LegendEntry>,
    ) -> Self {
        self.entries.extend(entries);
        self
    }
    /// Text styling, including ordinary reactive style inputs.
    pub fn labels(mut self, labels: &TextStyle<M>) -> Self {
        self.labels = labels.clone();
        self
    }
    /// The width and row height of each sample cell, in canvas units.
    ///
    /// # Panics
    /// If dimensions are not finite and positive.
    #[track_caller]
    pub fn sample_size(mut self, size: impl Into<Size>) -> Self {
        let size = size.into();
        assert!(
            size.width.is_finite()
                && size.height.is_finite()
                && size.width > 0.0
                && size.height > 0.0,
            "legend sample dimensions must be finite and positive"
        );
        self.sample = size;
        self
    }
    /// Separation between samples and text, and between rows.
    ///
    /// # Panics
    /// If the gap is negative or nonfinite.
    #[track_caller]
    pub fn gap(mut self, gap: f64) -> Self {
        assert!(
            gap.is_finite() && gap >= 0.0,
            "legend gap must be finite and nonnegative"
        );
        self.gap = gap;
        self
    }
}
impl<M: Model2d> Component<M> for Legend<M> {
    type Root = Group;

    fn map_root(
        mut self,
        update: impl FnOnce(Object<Group, M>) -> Object<Group, M>,
    ) -> Self {
        self.root = update(self.root);
        self
    }
}
/// Ordinary handles for one legend row, independently styleable and animatable.
#[derive(Clone, Copy, Debug)]
pub struct LegendEntryHandle {
    /// The row's parent for shared animation.
    pub root: Handle<Group>,
    /// The sample path.
    pub sample: Handle<Path>,
    /// The label text.
    pub label: Handle<Text>,
}
/// An inserted legend and its rows.
#[derive(Debug)]
pub struct LegendHandle {
    /// The common scene parent.
    pub root: Handle<Group>,
    /// Rows in entry order, excluding unnamed entries.
    pub entries: Vec<LegendEntryHandle>,
}
impl<M: Model2d> Insert<crate::Scene<M>> for Legend<M> {
    type Output = LegendHandle;
    fn insert(
        self,
        scene: &mut crate::Scene<M>,
        parent: Option<NodeId>,
    ) -> Self::Output {
        let root = self.root.insert(scene, parent);
        let mut entries = Vec::new();
        for entry in
            self.entries.into_iter().filter(|e| !e.name.is_empty())
        {
            let y = -(entries.len() as f64)
                * (self.sample.height + self.gap);
            let row =
                scene.add_to(root, Group::new().position((0.0, y)));
            let sample = scene.add_to(
                row,
                Path::new([
                    (0.0, -self.sample.height / 2.0),
                    (self.sample.width, -self.sample.height / 2.0),
                ])
                .stroke(entry.color, entry.width),
            );
            // A text's position marks the top of its block; centring the
            // first line's box on the sample centres its capitals, as
            // the line's spacing is split above and below the glyphs.
            let label: Object<Text, M> =
                Text::new(entry.name).style(&self.labels);
            let layout = &label.state().kind.layout;
            let half_line = layout.size * layout.line_height / 2.0;
            let label = scene.add_to(
                row,
                label.position((
                    self.sample.width + self.gap,
                    -self.sample.height / 2.0 + half_line,
                )),
            );
            entries.push(LegendEntryHandle {
                root: row,
                sample,
                label,
            });
        }
        LegendHandle { root, entries }
    }
}
