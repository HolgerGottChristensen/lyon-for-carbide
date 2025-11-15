use lyon_path::{EndpointId, LineJoin};
use lyon_path::math::{Point, point, Vector};
use crate::{StrokeAlignment, VertexId, VertexSource};
pub use stroke_vertex::StrokeVertex;
pub use stroke_tesselator::StrokeTessellator;

macro_rules! nan_check {
    ($($v:expr),+) => { $(debug_assert!(!crate::stroke::IsNan::is_nan(&$v));)+ };
}

mod stroke_tesselator;
mod stroke_builder;
mod stroke_builder_impl;
mod point_buffer;
mod stroke_vertex;
mod join;
mod util;
mod cap;
mod edge;

#[cfg(test)]
mod tests;

#[derive(Copy, Clone, Debug)]
pub(crate) struct SidePoints {
    prev: Point,
    next: Point,
    single_vertex: Option<Point>,
    prev_vertex: VertexId,
    next_vertex: VertexId,
}

#[derive(Copy, Clone, Debug)]
pub(crate) struct EndpointData {
    pub position: Point,
    pub half_width: f32,
    pub advancement: f32,
    pub line_join: LineJoin,
    pub alignment: StrokeAlignment,
    pub width: f32,
    pub src: VertexSource,
    pub side_points: [SidePoints; 2],
    pub fold: [bool; 2],
    pub is_flattening_step: bool,
}

impl EndpointData {
    pub(crate) fn positive_width(&self) -> f32 {
        match self.alignment {
            StrokeAlignment::Center => self.half_width,
            StrokeAlignment::Positive => self.width,
            StrokeAlignment::Negative => 0.0,
        }
    }

    pub(crate) fn negative_width(&self) -> f32 {
        match self.alignment {
            StrokeAlignment::Center => self.half_width,
            StrokeAlignment::Positive => 0.0,
            StrokeAlignment::Negative => self.width,
        }
    }
}

impl Default for EndpointData {
    fn default() -> Self {
        EndpointData {
            position: Point::zero(),
            half_width: f32::NAN,
            advancement: f32::NAN,
            line_join: LineJoin::Miter,
            alignment: StrokeAlignment::Center,
            width: f32::NAN,
            src: VertexSource::Endpoint {
                id: EndpointId::INVALID,
            },
            side_points: [SidePoints {
                prev: point(f32::NAN, f32::NAN),
                prev_vertex: VertexId::INVALID,
                next: point(f32::NAN, f32::NAN),
                next_vertex: VertexId::INVALID,
                single_vertex: None,
            }; 2],
            fold: [false, false],
            is_flattening_step: false,
        }
    }
}

trait IsNan {
    fn is_nan(&self) -> bool;
}

impl IsNan for f32 {
    fn is_nan(&self) -> bool {
        f32::is_nan(*self)
    }
}

impl IsNan for Point {
    fn is_nan(&self) -> bool {
        self.x.is_nan() || self.y.is_nan()
    }
}

impl IsNan for Vector {
    fn is_nan(&self) -> bool {
        self.x.is_nan() || self.y.is_nan()
    }
}