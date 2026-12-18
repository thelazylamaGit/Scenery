//! Nodes whose behaviour is their own code.

use std::any::Any;

/// A node that draws and behaves by its own code, for what boxes and text
/// can't express (a timeline's track, a curve editor). Made with
/// [`custom`](crate::custom); reached again with
/// [`Ui::widget`](crate::Ui::widget).
///
/// Measuring, painting, input and accessibility arrive as optional methods
/// with the passes that call them; a widget implements only what it needs.
pub trait Widget: Any {
    /// A short name for the widget in outlines and, later, the inspector:
    /// by default its type's name without the path.
    fn name(&self) -> &'static str {
        let path = std::any::type_name::<Self>();
        let base = path.split('<').next().unwrap_or(path);
        base.rsplit("::").next().unwrap_or(base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Track;
    impl Widget for Track {}

    struct Wrapper<T>(T);
    impl<T: 'static> Widget for Wrapper<T> {}

    #[test]
    fn names_drop_paths_and_parameters() {
        assert_eq!(Track.name(), "Track");
        assert_eq!(Wrapper(Track).name(), "Wrapper");
    }
}
