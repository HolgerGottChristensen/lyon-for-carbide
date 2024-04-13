use core::f32::consts::PI;
use lyon_path::{AttributeStore, LineJoin, Side};
use lyon_path::math::vector;
use crate::math_utils::compute_normal;
use crate::stroke::EndpointData;
use crate::stroke::stroke_vertex::{StrokeVertex, StrokeVertexData};
use crate::stroke::util::{circle_flattening_step, get_clip_intersections, miter_limit_is_exceeded, tessellate_arc};
use crate::{StrokeAlignment, StrokeGeometryBuilder, StrokeOptions, TessellationError};

#[cfg_attr(feature = "profiling", inline(never))]
pub(crate) fn compute_join_side_positions_fixed_width(
    prev: &EndpointData,
    join: &mut EndpointData,
    next: &EndpointData,
    miter_limit: f32,
    vertex: &mut StrokeVertexData,
) -> Result<(), TessellationError> {
    let prev_tangent = join.position - prev.position;
    let next_tangent = next.position - join.position;
    let prev_length = prev_tangent.length();
    let next_length = next_tangent.length();
    let prev_tangent = prev_tangent / prev_length;
    let next_tangent = next_tangent / next_length;

    if join.advancement.is_nan() {
        nan_check!(prev.advancement);
        nan_check!(prev_length);
        join.advancement = prev.advancement + prev_length;
    }
    vertex.advancement = join.advancement;

    let normal = compute_normal(prev_tangent, next_tangent);
    let (front_side, front_normal) = if prev_tangent.cross(next_tangent) >= 0.0 {
        (Side::Negative, -normal)
    } else {
        (Side::Positive, normal)
    };

    let back_side = !front_side;

    // The folding code path's threshold is a tad too eager when dealing with flattened curves due to
    // how flattening can create segments that are much smaller than the line width. In practice the
    // curve tends to cover the spike of the back vertex in a lot of cases. Unfortunately at the moment
    // the stroke tessellators force miter joins to be clipped in the folding case. Work around it by
    // disabling folding when a miter join is not clipped. That's often an indication that the join is not
    // sharp enough to generate a huge spike, although the spiking artifact will show up in some cases.
    // Better solutions could involve:
    //  - Using the distance between the curve control point and endpoint instead of the previous flattened
    //    segment in the spike detection heuristic.
    //  - Implement proper miter joins when the folding code is active.
    //  - Better integrating curves with the tessellator instead of only considering the previous and next
    //    flattened segment.
    let extruded_normal = front_normal * vertex.half_width;
    let unclipped_miter = (join.line_join == LineJoin::Miter
        || join.line_join == LineJoin::MiterClip)
        && !miter_limit_is_exceeded(front_normal, miter_limit);

    let mut fold = false;
    let angle_is_sharp = next_tangent.dot(prev_tangent) < 0.0;
    if !unclipped_miter && angle_is_sharp {
        // Project the back vertex on the previous and next edges and subtract the edge length
        // to see if the back vertex ends up further than the opposite endpoint of the edge.
        let d_next = extruded_normal.dot(-next_tangent) - next_length;
        let d_prev = extruded_normal.dot(prev_tangent) - prev_length;
        if d_next.min(d_prev) > 0.0 || normal.square_length() < 1e-5 {
            // Case of an overlapping stroke. In order to prevent the back vertex from creating a
            // spike outside of the stroke, we simply don't create it and we'll "fold" the join
            // instead.
            join.fold[front_side] = true;
            fold = true;
        }
    }

    let (positive, negative) = match vertex.alignment {
        StrokeAlignment::Center => (vertex.half_width, vertex.half_width),
        StrokeAlignment::Positive => (vertex.width, 0.0),
        StrokeAlignment::Negative => (0.0, vertex.width),
    };

    let normal0 = vector(-prev_tangent.y, prev_tangent.x);
    let normal1 = vector(-next_tangent.y, next_tangent.x);

    join.side_points[Side::Positive].prev = join.position + normal0 * positive;
    join.side_points[Side::Positive].next = join.position + normal1 * positive;

    join.side_points[Side::Negative].prev = join.position - normal0 * negative;
    join.side_points[Side::Negative].next = join.position - normal1 * negative;

    /*let n0 = vector(-prev_tangent.y, prev_tangent.x) * vertex.half_width;
    let n1 = vector(-next_tangent.y, next_tangent.x) * vertex.half_width;
    join.side_points[Side::Positive].prev = join.position + n0;
    join.side_points[Side::Positive].next = join.position + n1;
    join.side_points[Side::Negative].prev = join.position - n0;
    join.side_points[Side::Negative].next = join.position - n1;*/

    if !fold {
        let miter_pos = [
            join.position + normal * positive,
            join.position - normal * negative,
            //join.position + normal * vertex.half_width,
            //join.position - normal * vertex.half_width,
        ];

        join.side_points[back_side].single_vertex = Some(miter_pos[back_side]);
        if unclipped_miter {
            join.side_points[front_side].single_vertex = Some(miter_pos[front_side]);

        } else if join.line_join == LineJoin::MiterClip {
            let n0 = join.side_points[front_side].prev - join.position;
            let n1 = join.side_points[front_side].next - join.position;
            let (prev_normal, next_normal) =
                get_clip_intersections(n0, n1, front_normal, miter_limit * 0.5 * vertex.half_width);
            join.side_points[front_side].prev = join.position + prev_normal;
            join.side_points[front_side].next = join.position + next_normal;
        }
    }

    Ok(())
}

#[cfg_attr(feature = "profiling", inline(never))]
pub(crate) fn tessellate_join(
    join: &mut EndpointData,
    options: &StrokeOptions,
    vertex: &mut StrokeVertexData,
    attributes: &dyn AttributeStore,
    output: &mut dyn StrokeGeometryBuilder,
) -> Result<(), TessellationError> {
    let side_needs_join = [
        join.side_points[Side::Positive].single_vertex.is_none() && !join.fold[Side::Negative],
        join.side_points[Side::Negative].single_vertex.is_none() && !join.fold[Side::Positive],
    ];

    if !join.fold[Side::Positive] && !join.fold[Side::Negative] {
        // Tessellate the interior of the join.
        match side_needs_join {
            [true, true] => {
                output.add_triangle(
                    join.side_points[Side::Positive].prev_vertex,
                    join.side_points[Side::Positive].next_vertex,
                    join.side_points[Side::Negative].next_vertex,
                );

                output.add_triangle(
                    join.side_points[Side::Positive].prev_vertex,
                    join.side_points[Side::Negative].next_vertex,
                    join.side_points[Side::Negative].prev_vertex,
                );
            }
            [false, true] => {
                output.add_triangle(
                    join.side_points[Side::Negative].prev_vertex,
                    join.side_points[Side::Positive].prev_vertex,
                    join.side_points[Side::Negative].next_vertex,
                );
            }
            [true, false] => {
                output.add_triangle(
                    join.side_points[Side::Negative].prev_vertex,
                    join.side_points[Side::Positive].prev_vertex,
                    join.side_points[Side::Positive].next_vertex,
                );
            }
            [false, false] => {}
        }
    }

    // Tessellate the remaining specific shape for convex joins
    for side in [Side::Positive, Side::Negative] {
        if !side_needs_join[side] {
            continue;
        }

        if join.line_join == LineJoin::Round {
            tessellate_round_join(join, side, options, vertex, attributes, output)?;
        }
    }

    Ok(())
}

#[cfg_attr(feature = "profiling", inline(never))]
pub(crate) fn tessellate_round_join(
    join: &mut EndpointData,
    side: Side,
    options: &StrokeOptions,
    vertex: &mut StrokeVertexData,
    attributes: &dyn AttributeStore,
    output: &mut dyn StrokeGeometryBuilder,
) -> Result<(), TessellationError> {
    let center = join.position;
    let radius = join.half_width;
    let start_normal = join.side_points[side].prev - center;
    let end_normal = join.side_points[side].next - center;

    let mut start_vertex = join.side_points[side].prev_vertex;
    let mut end_vertex = join.side_points[side].next_vertex;

    let angle_sign = -side.to_f32();

    let mut start_angle = start_normal.angle_from_x_axis();
    let mut diff = start_angle.angle_to(end_normal.angle_from_x_axis());

    // if the angle is doesn't have the desired sign, adjust it.
    if diff.radians * angle_sign < 0.0 {
        diff.radians = angle_sign * (2.0 * PI - diff.radians.abs());
    }
    let mut end_angle = start_angle + diff;

    if side == Side::Negative {
        // Flip to keep consistent winding order.
        core::mem::swap(&mut start_angle, &mut end_angle);
        core::mem::swap(&mut start_vertex, &mut end_vertex);
    }

    // Compute the required number of subdivisions,
    let step = circle_flattening_step(radius, options.tolerance);
    let num_segments = (diff.radians.abs() / step).ceil();
    let num_subdivisions = num_segments.log2().round() as u32;

    vertex.side = side;

    tessellate_arc(
        (start_angle.radians, end_angle.radians),
        start_vertex,
        end_vertex,
        num_subdivisions,
        vertex,
        attributes,
        output,
    )
}

#[cfg_attr(feature = "profiling", inline(never))]
pub(crate) fn add_join_base_vertices(
    join: &mut EndpointData,
    vertex: &mut StrokeVertexData,
    attributes: &dyn AttributeStore,
    output: &mut dyn StrokeGeometryBuilder,
    side: Side,
) -> Result<(), TessellationError> {
    vertex.side = side;

    /*let side = match side {
        Side::Positive => Side::Positive,
        Side::Negative => Side::Negative,
    };*/

    let (positive, negative) = match join.alignment {
        StrokeAlignment::Center => (join.half_width, join.half_width),
        StrokeAlignment::Positive => (join.width, 0.0),
        StrokeAlignment::Negative => (0.0, join.width),
    };

    let width = match side {
        Side::Positive => positive,
        Side::Negative => negative,
    };

    if let Some(pos) = join.side_points[side].single_vertex {
        vertex.normal = (pos - join.position) / if width != 0.0 { width } else { 1.0 };
        //vertex.normal = (pos - join.position).try_normalize().unwrap_or(vector(0.0, 0.0));
        let vertex = output.add_stroke_vertex(StrokeVertex(vertex, attributes))?;
        join.side_points[side].prev_vertex = vertex;
        join.side_points[side].next_vertex = vertex;
    } else {
        vertex.normal = (join.side_points[side].prev - join.position) / if width != 0.0 { width } else { 1.0 };
        //vertex.normal = (join.side_points[side].prev - join.position).try_normalize().unwrap_or(vector(0.0, 0.0));
        let prev_vertex = output.add_stroke_vertex(StrokeVertex(vertex, attributes))?;

        vertex.normal = (join.side_points[side].next - join.position) / if width != 0.0 { width } else { 1.0 };
        //vertex.normal = (join.side_points[side].next - join.position).try_normalize().unwrap_or(vector(0.0, 0.0));
        let next_vertex = output.add_stroke_vertex(StrokeVertex(vertex, attributes))?;

        join.side_points[side].prev_vertex = prev_vertex;
        join.side_points[side].next_vertex = next_vertex;
    }

    Ok(())
}

// TODO: the naming is a bit confusing. We do half of the work to compute the join's side positions
// in compute_side_attachment_positions.
#[cfg_attr(feature = "profiling", inline(never))]
pub(crate) fn compute_join_side_positions(
    prev: &EndpointData,
    join: &mut EndpointData,
    next: &EndpointData,
    miter_limit: f32,
    side: Side,
) {
    nan_check!(join.position);
    nan_check!(prev.side_points[side].next);
    nan_check!(join.side_points[side].next);

    let sign = side.to_f32();
    let v0 = (join.side_points[side].prev - prev.side_points[side].next).normalize();
    let v1 = (next.side_points[side].prev - join.side_points[side].next).normalize();
    let inward = v0.cross(v1) * sign > 0.0;
    let forward = v0.dot(v1) > 0.0;

    let normal = compute_normal(v0, v1) * sign;
    let path_v0 = (join.position - prev.position).normalize();
    let path_v1 = (next.position - join.position).normalize();

    nan_check!(v0, v1);

    let normal_same_side = (v0 + v1).dot(path_v0 + path_v1) >= 0.0;

    // We must watch out for special cases where the previous or next edge is small relative
    // to the line width. Our workaround only applies to "sharp" angles (more than 90 degrees).
    let angle_is_sharp = inward && !forward && normal_same_side;
    if angle_is_sharp {
        // Project the back vertex on the previous and next edges and subtract the edge length
        // to see if the back vertex ends up further than the opposite endpoint of the edge.
        let extruded_normal = normal * join.half_width;
        let prev_length = join.advancement - prev.advancement;
        let next_length = next.advancement - join.advancement;
        let d_next = extruded_normal.dot(v1) - next_length;
        let d_prev = extruded_normal.dot(-v0) - prev_length;

        if d_next.min(d_prev) >= 0.0 || normal.square_length() < 1e-5 {
            // Case of an overlapping stroke. In order to prevent the back vertex to create a
            // spike outside of the stroke, we simply don't create it and we'll "fold" the join
            // instead.
            join.fold[side] = true;
        }
    }

    // For concave sides we'll simply connect at the intersection of the two side edges.
    let concave = inward && normal_same_side && !join.fold[side];

    if concave
        || ((join.line_join == LineJoin::Miter || join.line_join == LineJoin::MiterClip)
        && !miter_limit_is_exceeded(normal, miter_limit))
    {
        let p = join.position + normal * join.half_width;
        join.side_points[side].single_vertex = Some(p);
    } else if join.line_join == LineJoin::MiterClip {
        // It is convenient to handle the miter-clip case here by simply moving
        // tow points on this side to the clip line.
        // This way the rest of the code doesn't differentiate between miter and miter-clip.
        let n0 = join.side_points[side].prev - join.position;
        let n1 = join.side_points[side].next - join.position;
        let (prev_normal, next_normal) =
            get_clip_intersections(n0, n1, normal, miter_limit * 0.5 * join.half_width);
        join.side_points[side].prev = join.position + prev_normal;
        join.side_points[side].next = join.position + next_normal;
        nan_check!(n0, n1, prev_normal, next_normal);
        nan_check!(join.side_points[side].prev);
        nan_check!(join.side_points[side].next);
    }
}