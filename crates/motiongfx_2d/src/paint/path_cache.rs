//! Path drawing: the visible part of each path, cached until the path's
//! geometry or visible range changes.

use std::sync::Arc;

use kurbo::{Affine, BezPath};
use peniko_motiongfx::trace::Trace;
use scenery_render::{Paint, Sink, StrokePaint};

use super::outline::Outline;
use crate::Path;

pub(crate) struct PathGeometry {
    source: Arc<BezPath>,
    range: (f64, f64),
    /// Shared with the sink each frame rather than copied.
    pub(crate) visible: Arc<BezPath>,
    #[cfg(test)]
    pub(crate) rebuilds: usize,
}

impl PathGeometry {
    pub(crate) fn new(path: &Path) -> Self {
        Self {
            source: path.geometry.clone(),
            range: (path.start, path.end),
            visible: Arc::new(
                path.geometry
                    .trace_range(path.start as f32, path.end as f32),
            ),
            #[cfg(test)]
            rebuilds: 1,
        }
    }

    pub(crate) fn paint(
        &mut self,
        path: &Path,
        sink: &mut impl Sink,
        screen: Affine,
    ) {
        if !Arc::ptr_eq(&self.source, &path.geometry)
            || self.range != (path.start, path.end)
        {
            *self = Self {
                #[cfg(test)]
                rebuilds: self.rebuilds + 1,
                ..Self::new(path)
            };
        }
        let opacity = path.opacity.clamp(0.0, 1.0) as f32;
        let Some((style, color)) = path.outline(opacity) else {
            return;
        };
        if self.visible.is_empty() {
            return;
        }
        let xf = screen
            * Affine::translate((
                path.transform.position.x,
                -path.transform.position.y,
            ))
            * Affine::rotate(-path.transform.rotation)
            * Affine::scale_non_uniform(
                path.transform.scale,
                -path.transform.scale,
            );
        sink.path(
            xf,
            &self.visible,
            Paint {
                fill: None,
                stroke: Some(StrokePaint {
                    style: &style,
                    color,
                }),
            },
        );
    }
}
