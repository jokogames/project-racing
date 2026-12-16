// One gauge of the HUD's cluster: a slanted bar cut into cells over a dark plate, lit from its
// start, or from its middle out both ways (see gauges.rs). Every number is a vec4, which WebGL2's
// uniform rules want.

#import bevy_ui::ui_vertex_output::UiVertexOutput

struct Bar {
    // The room left around the bar for its glow, in pixels; how far its ends slant, in pixels
    // across for each pixel down; 1 for a bar that fills from its middle out; how many equal cells.
    shape: vec4<f32>,
    // The share lit; how bright it burns, 1 being plain; how white its tip is; how strongly it
    // glows.
    fill: vec4<f32>,
    // Where the bar is cut besides, as shares, negative for nowhere.
    cuts: vec4<f32>,
    // The lit color and the plate's, straight alpha.
    color: vec4<f32>,
    plate: vec4<f32>,
};

@group(1) @binding(0) var<uniform> bar: Bar;

// Half the gap a cut leaves, in pixels.
const GAP: f32 = 1.2;

// 1 away from a cut standing at `at` pixels, 0 on it.
fn clear_of(x: f32, at: f32) -> f32 {
    return smoothstep(GAP - 0.5, GAP + 0.5, abs(x - at));
}

// A cut at `share` of the bar, or none if it is negative.
fn cut_at(x: f32, long: f32, share: f32) -> f32 {
    return select(clear_of(x, long * share), 1.0, share < 0.0);
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let p = (in.uv - vec2<f32>(0.5)) * in.size;
    let half_size = in.size * 0.5 - vec2<f32>(bar.shape.x);
    let mirrored = bar.shape.z > 0.5;
    // Along the bar, in pixels from where it starts to fill, and how long it is. Both ends slant
    // inward, whichever way it fills.
    let side = abs(p.x) + bar.shape.y * p.y;
    let along = select(p.x + half_size.x, side, mirrored);
    let long = select(half_size.x * 2.0, half_size.x, mirrored);

    // How far outside the bar, in pixels, negative inside.
    let out = max(side - half_size.x, abs(p.y) - half_size.y);
    var inside = 1.0 - smoothstep(-0.5, 0.5, out);
    let cells = bar.shape.w;
    for (var i = 1; i < 8; i = i + 1) {
        if (f32(i) < cells - 0.5) {
            inside = inside * clear_of(along, long * f32(i) / cells);
        }
    }
    inside = inside * cut_at(along, long, bar.cuts.x) * cut_at(along, long, bar.cuts.y)
        * cut_at(along, long, bar.cuts.z) * cut_at(along, long, bar.cuts.w);

    let tip = bar.fill.x * long;
    let any_lit = step(0.0005, bar.fill.x);
    let lit = (1.0 - smoothstep(tip - 0.5, tip + 0.5, along)) * any_lit;
    // Lighter along its top edge and toward its tip.
    let down = clamp(p.y / max(half_size.y, 1.0) * 0.5 + 0.5, 0.0, 1.0);
    let shade = mix(0.72, 1.0, clamp(along / max(tip, 1.0), 0.0, 1.0)) * mix(1.15, 0.85, down);
    let white = clamp(1.0 - (tip - along) / 5.0, 0.0, 1.0) * bar.fill.z;
    let light = mix(bar.color.rgb * shade * bar.fill.y, vec3<f32>(1.0), white);

    // The plate, with a brighter line along its bottom so an empty bar still reads.
    let edge = smoothstep(half_size.y - 1.5, half_size.y - 0.5, p.y) * 0.35;
    let plate = mix(bar.plate.rgb, vec3<f32>(0.6, 0.7, 0.9), edge);
    let body = mix(plate, light, lit);
    let body_alpha = inside * mix(bar.plate.a, bar.color.a, lit);

    // A soft glow around what is lit, under the bar itself.
    let off = length(vec2<f32>(max(along - tip, 0.0), max(abs(p.y) - half_size.y, 0.0)));
    let halo = exp(-off * off / max(bar.shape.x * bar.shape.x * 0.16, 1.0))
        * bar.fill.w * any_lit * bar.color.a * smoothstep(-0.5, 0.5, out);
    let alpha = body_alpha + halo * (1.0 - body_alpha);
    let rgb = (body * body_alpha + bar.color.rgb * halo * (1.0 - body_alpha)) / max(alpha, 0.0001);
    return vec4<f32>(rgb, alpha);
}
