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
    let mut p0_neg = p0.side_points[Side::Negative].next_vertex;
    let mut p0_pos = p0.side_points[Side::Positive].next_vertex;
    let mut p1_neg = p1.side_points[Side::Negative].prev_vertex;
    let mut p1_pos = p1.side_points[Side::Positive].prev_vertex;

    if p0.fold[Side::Positive] {
        p0_neg = p0.side_points[Side::Positive].prev_vertex;
    }
    if p0.fold[Side::Negative] {
        p0_pos = p0.side_points[Side::Negative].prev_vertex;
    }
    if p1.fold[Side::Positive] {
        p1_neg = p1.side_points[Side::Positive].next_vertex;
    }
    if p1.fold[Side::Negative] {
        p1_pos = p1.side_points[Side::Negative].next_vertex;
    }

    output.add_triangle(p0_neg, p0_pos, p1_pos);
    output.add_triangle_direction(p0.position, p1.position, p0.advancement);

    output.add_triangle(p0_neg, p1_pos, p1_neg);
    output.add_triangle_direction(p0.position, p1.position, p0.advancement);
}

pub(crate) fn tessellate_last_edge(
    p0: &EndpointData,
    p1: &mut EndpointData,
    is_first_edge: bool,
    options: &StrokeOptions,
    vertex: &mut StrokeVertexData,
    attributes: &dyn AttributeStore,
    output: &mut dyn StrokeGeometryBuilder,
) -> Result<(), TessellationError> {
    let v = p1.position - p0.position;
    p1.advancement = p0.advancement + v.length();

    vertex.src = p1.src;
    vertex.position_on_path = p1.position;
    vertex.advancement = p1.advancement;
    vertex.half_width = p1.half_width;
    vertex.buffer_is_valid = false;

    let sides = [Side::Positive, Side::Negative];

    for side in 0..2 {
        let w = match (p1.alignment, sides[side]) {
            (StrokeAlignment::Center, _) => p1.half_width,
            (StrokeAlignment::Positive, Side::Positive) => p1.width,
            (StrokeAlignment::Negative, Side::Positive) => 0.0,
            (StrokeAlignment::Positive, Side::Negative) => 0.0,
            (StrokeAlignment::Negative, Side::Negative) => p1.width,
        };

        vertex.side = sides[side];
        vertex.normal = (p1.side_points[side].prev - p1.position) / if w != 0.0 { w } else { 1.0 }; //.try_normalize().unwrap_or(vector(0.0, 0.0));
        let prev_vertex = output.add_stroke_vertex(StrokeVertex(vertex, attributes))?;
        p1.side_points[side].prev_vertex = prev_vertex;
    }

    // Skip the edge triangles if it is also the first edge (tessellate_first_edge will do it).
    if !is_first_edge {
        add_edge_triangles(p0, p1, output);
    }

    if options.end_cap == LineCap::Round {
        tessellate_round_cap(
            p1.position,
            p1.half_width,
            p1.side_points[Side::Positive].prev - p1.position,
            p1.side_points[Side::Positive].prev_vertex,
            p1.side_points[Side::Negative].prev_vertex,
            v,
            options,
            false,
            vertex,
            attributes,
            output,
        )?;
    }

    Ok(())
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
    vertex.position_on_path = first.position;
    vertex.advancement = first.advancement;
    vertex.half_width = first.half_width;
    vertex.buffer_is_valid = false;

    let sides = [Side::Positive, Side::Negative];

    for side in 0..2 {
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
        }

        let w = match (first.alignment, sides[side]) {
            (StrokeAlignment::Center, _) => first.half_width,
            (StrokeAlignment::Positive, Side::Positive) => first.width,
            (StrokeAlignment::Negative, Side::Positive) => 0.0,
            (StrokeAlignment::Positive, Side::Negative) => 0.0,
            (StrokeAlignment::Negative, Side::Negative) => first.width,
        };

        vertex.side = sides[side];
        vertex.normal = (side_position - first.position) / if w != 0.0 { w } else { 1.0 }; //.try_normalize().unwrap_or(vector(0.0, 0.0));
        first.side_points[side].next_vertex = output.add_stroke_vertex(StrokeVertex(vertex, attributes))?;
    }

    // Tessellate the edge between prev and join.
    add_edge_triangles(first, second, output);

    if let LineCap::Round = options.start_cap {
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