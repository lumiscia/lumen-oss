// Reading a mask as `MaskMode` says, appended with `color.wgsl`.

const LUMEN_MASK_MODE_LUMA: u32 = 1u;
const LUMEN_MASK_MODE_RED: u32 = 2u;
const LUMEN_MASK_MODE_GREEN: u32 = 3u;
const LUMEN_MASK_MODE_BLUE: u32 = 4u;

// Matte value of one texel of the (possibly blurred) mask, read by `MaskMode` `mode`. Luma is
// taken over black: the Rec. 709 luminance of the premultiplied working-space colour, so
// antialiased edges keep their coverage. A single channel is read as stored. Each is linear in the
// premultiplied channels, so a blur can run on the colour and be reduced to a matte afterwards.
fn lumen_matte_of(texel: vec4<f32>, mode: u32) -> f32 {
    switch (mode) {
        case LUMEN_MASK_MODE_LUMA: {
            return dot(texel.rgb, LUMEN_REC709_LUMA);
        }
        case LUMEN_MASK_MODE_RED: {
            return texel.r;
        }
        case LUMEN_MASK_MODE_GREEN: {
            return texel.g;
        }
        case LUMEN_MASK_MODE_BLUE: {
            return texel.b;
        }
        default: {
            return texel.a;
        }
    }
}
