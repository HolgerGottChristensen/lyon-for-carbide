use lyon_path::math::{Point, Vector};
use lyon_path::{Attributes, AttributeStore, Side};
use crate::{StrokeAlignment, VertexSource};

/// Extra vertex information from the `StrokeTessellator`.
#[derive(Debug)]
pub(crate) struct StrokeVertexData<'l> {
    pub(crate) prev_position_on_path: Option<Point>,
    pub(crate) position_on_path: Point,
    pub(crate) next_position_on_path: Option<Point>,
    pub(crate) half_width: f32,
    pub(crate) width: f32,
    pub(crate) alignment: StrokeAlignment,
    pub(crate) normal: Vector,
    pub(crate) advancement: f32,
    pub(crate) side: Side,
    pub(crate) src: VertexSource,
    pub(crate) buffer: &'l mut [f32],
    pub(crate) buffer_is_valid: bool,
}

/// Extra vertex information from the `StrokeTessellator` accessible when building vertices.
#[derive(Debug)]
pub struct StrokeVertex<'a, 'b>(
    pub(crate) &'b mut StrokeVertexData<'a>,
    pub(crate) &'b dyn AttributeStore,
);

impl<'a, 'b> StrokeVertex<'a, 'b> {
    /// The vertex position.
    #[inline]
    pub fn position(&self) -> Point {
        self.0.position_on_path + self.0.normal * match (self.0.alignment, self.0.side) {
            (StrokeAlignment::Center, _) => self.0.half_width,

            (StrokeAlignment::Positive, Side::Positive) => self.0.width,
            (StrokeAlignment::Negative, Side::Positive) => 0.0,

            (StrokeAlignment::Positive, Side::Negative) => 0.0,
            (StrokeAlignment::Negative, Side::Negative) => self.0.width,
        }
    }

    /// Normal at this vertex.
    ///
    /// The length of the provided normal is such that displacing the vertex along it
    /// inflates the stroke by 2.0 (1.0 on each side).
    #[inline]
    pub fn normal(&self) -> Vector {
        self.0.normal
    }

    /// Position of this vertex on the path, unaffected by the line width.
    #[inline]
    pub fn position_on_path(&self) -> Point {
        self.0.position_on_path
    }

    #[inline]
    pub fn prev_position_on_path(&self) -> Option<Point> {
        self.0.prev_position_on_path
    }

    #[inline]
    pub fn next_position_on_path(&self) -> Option<Point> {
        self.0.next_position_on_path
    }

    /// The line width at this vertex.
    ///
    /// If a line width modifier is set via `StrokeOptions::variable_line_width`, the
    /// returned line width is equal to `StrokeOptions::line_width` multiplied by the
    /// line width modifier at this vertex.
    #[inline]
    pub fn line_width(&self) -> f32 {
        self.0.half_width * 2.0
    }

    /// How far along the path this vertex is.
    #[inline]
    pub fn advancement(&self) -> f32 {
        self.0.advancement
    }

    /// Whether the vertex is on the positive or negative side of the path.
    #[inline]
    pub fn side(&self) -> Side {
        self.0.side
    }

    /// Returns the source of this vertex.
    #[inline]
    pub fn source(&self) -> VertexSource {
        self.0.src
    }

    /// Computes and returns the custom attributes for this vertex.
    ///
    /// The attributes are interpolated along the edges on which this vertex is.
    /// This can include multiple edges if the vertex is at an intersection.
    #[inline]
    pub fn interpolated_attributes(&mut self) -> Attributes {
        if self.0.buffer_is_valid {
            return self.0.buffer;
        }

        match self.0.src {
            VertexSource::Endpoint { id } => self.1.get(id),
            VertexSource::Edge { from, to, t } => {
                let a = self.1.get(from);
                let b = self.1.get(to);
                for i in 0..self.0.buffer.len() {
                    self.0.buffer[i] = a[i] * (1.0 - t) + b[i] * t;
                }
                self.0.buffer_is_valid = true;

                self.0.buffer
            }
        }
    }
}