use lyon_path::{AttributeStore, LineCap, Side};
use crate::stroke::EndpointData;
use crate::{StrokeAlignment, StrokeGeometryBuilder, StrokeOptions, TessellationError};
use crate::geom::Line;
use crate::geom::utils::tangent;
use crate::stroke::cap::tessellate_round_cap;
use crate::stroke::stroke_vertex::{StrokeVertex, StrokeVertexData};

#[cfg_attr(feature = "profiling", inline(never))]
pub(crate) fn add_edge_triangles(
    p0: &EndpointData,
    p1: &EndpointData,
    output: &mut dyn StrokeGeometryBuilder,
) {
    let p0_neg = if p0.fold[Side::Positive] {
        p0.side_points[Side::Positive].prev_vertex
    } else {
        p0.side_points[Side::Negative].next_vertex
    };

    let p0_pos = if p0.fold[Side::Negative] {
        p0.side_points[Side::Negative].prev_vertex
    } else {
        p0.side_points[Side::Positive].next_vertex
    };

    let p1_neg = if p1.fold[Side::Positive] {
        p1.side_points[Side::Positive].next_vertex
    } else {
        p1.side_points[Side::Negative].prev_vertex
    };

    let p1_pos = if p1.fold[Side::Negative] {
        p1.side_points[Side::Negative].next_vertex
    } else {
        p1.side_points[Side::Positive].prev_vertex
    };

    StrokeGeometryBuilder::add_triangle(output, p0_neg, p0_pos, p1_pos, p0.position, p1.position, p0.advancement);

    StrokeGeometryBuilder::add_triangle(output, p0_neg, p1_pos, p1_neg, p0.position, p1.position, p0.advancement);
}

pub(crate) fn tessellate_first_edge(
    first: &mut EndpointData,
    second: &EndpointData,
    options: &StrokeOptions,
    vertex: &mut StrokeVertexData,
    attributes: &dyn AttributeStore,
    output: &mut dyn StrokeGeometryBuilder,
) -> Result<(), TessellationError> {
    vertex.src = first.src;
    vertex.prev_position_on_path = None;
    vertex.position_on_path = first.position;
    vertex.next_position_on_path = Some(second.position);
    vertex.advancement = first.advancement;
    vertex.half_width = first.half_width;
    vertex.buffer_is_valid = false;

    let mut position = first.position;
    let mut advancement = 0.0;

    for side in [Side::Positive, Side::Negative] {
        let mut side_position = first.side_points[side].next;

        let clip = match options.start_cap {
            LineCap::Square => Some(first.half_width),
            LineCap::Butt => Some(0.0),
            _ => None,
        };

        if let Some(clip) = clip {
            let normal = (first.position - second.position).normalize();
            let clip_line = Line {
                point: first.position + normal * clip,
                vector: tangent(normal),
            };
            let side_line = Line {
                point: side_position,
                vector: side_position - second.side_points[side].prev,
            };

            let intersection = clip_line
                .to_f64()
                .intersection(&side_line.to_f64())
                .map(|p| p.to_f32())
                .unwrap_or(first.side_points[side].next);
            side_position = intersection;
            position = first.position + normal * clip;
            advancement = -clip;
        }

        let w = match (first.alignment, side) {
            (StrokeAlignment::Center, _) => first.half_width,

            (StrokeAlignment::Positive, Side::Positive) => first.width,
            (StrokeAlignment::Negative, Side::Positive) => 1.0,

            (StrokeAlignment::Positive, Side::Negative) => 1.0,
            (StrokeAlignment::Negative, Side::Negative) => first.width,
        };

        vertex.side = side;
        vertex.normal = (side_position - first.position) / w;
        first.side_points[side].next_vertex = output.add_stroke_vertex(StrokeVertex(vertex, attributes))?;
    }

    first.advancement = advancement;
    first.position = position;

    // Tessellate the edge between prev and join.
    add_edge_triangles(first, second, output);

    if options.start_cap == LineCap::Round {
        tessellate_round_cap(
            first.position,
            first.half_width,
            first.side_points[Side::Negative].next - first.position,
            first.side_points[Side::Negative].next_vertex,
            first.side_points[Side::Positive].next_vertex,
            first.position - second.position,
            options,
            true,
            vertex,
            attributes,
            output,
        )?
    }

    Ok(())
}

pub(crate) fn tessellate_last_edge(
    second_last: &EndpointData,
    last: &mut EndpointData,
    is_first_edge: bool,
    options: &StrokeOptions,
    vertex: &mut StrokeVertexData,
    attributes: &dyn AttributeStore,
    output: &mut dyn StrokeGeometryBuilder,
) -> Result<(), TessellationError> {
    let edge_normal = last.position - second_last.position;
    last.advancement = second_last.advancement + edge_normal.length();

    vertex.src = last.src;
    vertex.prev_position_on_path = Some(second_last.position);
    vertex.position_on_path = last.position;
    vertex.next_position_on_path = None;
    vertex.advancement = last.advancement;
    vertex.half_width = last.half_width;
    vertex.buffer_is_valid = false;

    let mut position = last.position;

    for side in [Side::Positive, Side::Negative] {
        let mut side_position = last.side_points[side].prev;

        let clip = match options.end_cap {
            LineCap::Square => Some(last.half_width),
            LineCap::Butt => Some(0.0),
            _ => None,
        };

        if let Some(clip) = clip {
            let normal = (last.position - second_last.position).normalize();
            let clip_line = Line {
                point: last.position + normal * clip,
                vector: tangent(normal),
            };
            let side_line = Line {
                point: side_position,
                vector: side_position - second_last.side_points[side].next,
            };

            let intersection = clip_line
                .to_f64()
                .intersection(&side_line.to_f64())
                .map(|p| p.to_f32())
                .unwrap_or(last.side_points[side].prev);
            side_position = intersection;
            position = last.position + normal * clip;
        }

        let w = match (last.alignment, side) {
            (StrokeAlignment::Center, _) => last.half_width,

            (StrokeAlignment::Positive, Side::Positive) => last.width,
            (StrokeAlignment::Negative, Side::Positive) => 1.0,

            (StrokeAlignment::Positive, Side::Negative) => 1.0,
            (StrokeAlignment::Negative, Side::Negative) => last.width,
        };

        vertex.side = side;
        vertex.normal = (side_position - last.position) / w;
        let prev_vertex = output.add_stroke_vertex(StrokeVertex(vertex, attributes))?;
        last.side_points[side].prev_vertex = prev_vertex;
    }

    last.position = position;

    // Skip the edge triangles if it is also the first edge (tessellate_first_edge will do it).
    if !is_first_edge {
        add_edge_triangles(second_last, last, output);
    }

    if options.end_cap == LineCap::Round {
        tessellate_round_cap(
            last.position,
            last.half_width,
            last.side_points[Side::Positive].prev - last.position,
            last.side_points[Side::Positive].prev_vertex,
            last.side_points[Side::Negative].prev_vertex,
            edge_normal,
            options,
            false,
            vertex,
            attributes,
            output,
        )?;
    }

    Ok(())
}