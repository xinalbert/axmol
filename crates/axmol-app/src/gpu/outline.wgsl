@group(0) @binding(0) var pick_ids: texture_2d<u32>;
@group(0) @binding(1) var<storage, read> selected: array<u32>;
@group(0) @binding(2) var<uniform> outline_color: vec4f;

@vertex
fn vs_outline(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4f {
    let corners = array(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    return vec4f(corners[vertex], 0.0, 1.0);
}

fn is_selected(id: u32) -> bool {
    return id != 0u && id <= arrayLength(&selected) && selected[id - 1u] != 0u;
}

@fragment
fn fs_outline(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(position.xy);
    let center = textureLoad(pick_ids, pixel, 0).x;
    let center_selected = is_selected(center);
    if center != 0u && !center_selected {
        discard;
    }

    let bounds = vec2i(textureDimensions(pick_ids));
    let offsets = array(
        vec2i(-1, 0), vec2i(1, 0), vec2i(0, -1), vec2i(0, 1),
        vec2i(-1, -1), vec2i(1, -1), vec2i(-1, 1), vec2i(1, 1),
    );
    for (var i = 0u; i < 8u; i += 1u) {
        let neighbor_pixel = pixel + offsets[i] * i32(outline_color.w);
        if any(neighbor_pixel < vec2i(0)) || any(neighbor_pixel >= bounds) {
            continue;
        }
        let neighbor = textureLoad(pick_ids, neighbor_pixel, 0).x;
        if neighbor == center {
            continue;
        }
        // Put the outline on the background or on the selected side of a shared edge.
        if select(is_selected(neighbor), neighbor != 0u && !is_selected(neighbor), center_selected) {
            return vec4f(outline_color.rgb, 1.0);
        }
    }
    discard;
}
