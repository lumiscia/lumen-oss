//! WebCodecs YUV frames as the engine reads them: the planes a pixel format lays out, and the
//! colour a source's tags describe.

use lumen_engine::media::{
    ChromaSubsampling, ColorPrimaries, Rotation, TransferFunction, YuvChroma, YuvColor, YuvFormat,
    YuvFrame, YuvLayout, YuvMatrix, YuvPlane,
};

pub(super) struct YuvInput<'a> {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) format: &'a str,
    pub(super) offsets: &'a [u32],
    pub(super) strides: &'a [u32],
    pub(super) matrix: Option<&'a str>,
    pub(super) primaries: Option<&'a str>,
    pub(super) transfer: Option<&'a str>,
    pub(super) full_range: bool,
    pub(super) rotation: u32,
}

/// How a WebCodecs YUV pixel format lays out its planes.
struct YuvKind {
    subsampling: ChromaSubsampling,
    depth: u8,
    interleaved: bool,
    alpha: bool,
}

/// The layout of a WebCodecs YUV pixel format. Samples deeper than 8 bits are 16-bit little-endian
/// with the value in the low bits.
fn yuv_kind(format: &str) -> Option<YuvKind> {
    if format == "NV12" {
        return Some(YuvKind {
            subsampling: ChromaSubsampling::Yuv420,
            depth: 8,
            interleaved: true,
            alpha: false,
        });
    }
    let rest = format.strip_prefix('I')?;
    let subsampling = match rest.get(..3)? {
        "420" => ChromaSubsampling::Yuv420,
        "422" => ChromaSubsampling::Yuv422,
        "444" => ChromaSubsampling::Yuv444,
        _ => return None,
    };
    let (alpha, depth) = match &rest[3..] {
        "" => (false, 8),
        "A" => (true, 8),
        "P10" => (false, 10),
        "P12" => (false, 12),
        "AP10" => (true, 10),
        "AP12" => (true, 12),
        _ => return None,
    };
    Some(YuvKind {
        subsampling,
        depth,
        interleaved: false,
        alpha,
    })
}

/// The matrix a WebCodecs `VideoMatrixCoefficients` tag names, or the engine's untagged rule when the
/// tag is missing or not one the engine converts with.
fn yuv_matrix(tag: Option<&str>, height: u32) -> YuvMatrix {
    match tag {
        Some("bt709") => YuvMatrix::Bt709,
        Some("bt470bg" | "smpte170m") => YuvMatrix::Bt601,
        Some("bt2020-ncl") => YuvMatrix::Bt2020,
        _ => YuvMatrix::untagged(height),
    }
}

/// The colour a source's WebCodecs tags describe, read as a render reads FFmpeg's: primaries and
/// transfers the engine doesn't convert read as BT.709 and SDR.
fn yuv_color(input: &YuvInput<'_>) -> YuvColor {
    let primaries = match input.primaries {
        Some("bt2020") => ColorPrimaries::Bt2020,
        Some("smpte432") => ColorPrimaries::DisplayP3,
        _ => ColorPrimaries::Bt709,
    };
    let transfer = match input.transfer {
        Some("pq") => TransferFunction::Pq,
        Some("hlg") => TransferFunction::Hlg,
        _ => TransferFunction::Sdr,
    };
    YuvColor {
        primaries,
        transfer,
        ..YuvColor::sdr(yuv_matrix(input.matrix, input.height), input.full_range)
    }
}

/// The tags of `input` that `yuv_color` reads without converting, worded as a render's warning
/// of them. Missing tags ask for nothing.
pub(super) fn unsupported_color(input: &YuvInput<'_>) -> Option<String> {
    let transfer = input
        .transfer
        .filter(|tag| !matches!(*tag, "bt709" | "smpte170m" | "iec61966-2-1" | "pq" | "hlg"))
        .map(|tag| format!("its `{tag}` transfer is read as SDR"));
    let primaries = input
        .primaries
        .filter(|tag| {
            !matches!(
                *tag,
                "bt709" | "bt470bg" | "smpte170m" | "bt2020" | "smpte432"
            )
        })
        .map(|tag| format!("its `{tag}` primaries are read as BT.709"));
    let notes: Vec<_> = [transfer, primaries].into_iter().flatten().collect();
    (!notes.is_empty()).then(|| {
        format!(
            "{}, which the renderer doesn't convert",
            notes.join(" and ")
        )
    })
}

pub(super) fn yuv_frame(input: YuvInput<'_>, data: Vec<u8>) -> Result<YuvFrame, String> {
    let color = yuv_color(&input);
    let YuvInput {
        width,
        height,
        format,
        offsets,
        strides,
        rotation,
        ..
    } = input;
    let kind =
        yuv_kind(format).ok_or_else(|| format!("unsupported video frame format {format}"))?;
    let rotation = Rotation::from_degrees(rotation)
        .ok_or_else(|| format!("unsupported video frame rotation {rotation}"))?;
    let planes = 2 + usize::from(!kind.interleaved) + usize::from(kind.alpha);
    if offsets.len() != planes || strides.len() != planes {
        return Err(format!(
            "{format} has {planes} planes, got {} offsets and {} strides",
            offsets.len(),
            strides.len()
        ));
    }
    let mut places = offsets
        .iter()
        .zip(strides)
        .map(|(offset, stride)| YuvPlane {
            offset: *offset as usize,
            stride: *stride as usize,
        });
    let mut next = || places.next().expect("plane count is checked");
    let luma = next();
    let chroma = if kind.interleaved {
        YuvChroma::Interleaved(next())
    } else {
        YuvChroma::Planar {
            u: next(),
            v: next(),
        }
    };
    let alpha = kind.alpha.then(&mut next);
    let frame = YuvFrame {
        format: YuvFormat {
            width,
            height,
            subsampling: kind.subsampling,
            depth: kind.depth,
            msb_aligned: false,
            color,
            rotation,
        },
        layout: YuvLayout {
            luma,
            chroma,
            alpha,
        },
        data: std::sync::Arc::new(data),
    };
    frame.validate()?;
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn yuv_input<'a>(format: &'a str, offsets: &'a [u32], strides: &'a [u32]) -> YuvInput<'a> {
        YuvInput {
            width: 4,
            height: 2,
            format,
            offsets,
            strides,
            matrix: None,
            primaries: None,
            transfer: None,
            full_range: false,
            rotation: 0,
        }
    }

    #[test]
    fn webcodecs_formats_map_to_their_planes() {
        let nv12 = yuv_frame(yuv_input("NV12", &[0, 8], &[4, 4]), vec![0; 12]).unwrap();
        assert!(matches!(nv12.layout.chroma, YuvChroma::Interleaved(_)));
        assert_eq!(nv12.format.depth, 8);

        let i422_10a = yuv_frame(
            yuv_input("I422AP10", &[0, 16, 24, 32], &[8, 4, 4, 8]),
            vec![0; 48],
        )
        .unwrap();
        assert!(matches!(i422_10a.layout.chroma, YuvChroma::Planar { .. }));
        assert!(i422_10a.layout.alpha.is_some());
        assert_eq!(i422_10a.format.depth, 10);
        assert_eq!(i422_10a.format.subsampling, ChromaSubsampling::Yuv422);

        for format in [
            "I420", "I420A", "I420P10", "I420P12", "I420AP10", "I420AP12", "I422", "I422A",
            "I422P10", "I422P12", "I422AP12", "I444", "I444A", "I444P10", "I444P12", "I444AP10",
        ] {
            assert!(yuv_kind(format).is_some(), "{format}");
        }
        for format in ["RGBA", "NV21", "I410", "I420P8", "I420AP", ""] {
            assert!(yuv_kind(format).is_none(), "{format}");
        }
    }

    #[test]
    fn untagged_or_unknown_matrix_follows_the_engine_rule() {
        assert_eq!(yuv_matrix(Some("bt709"), 100), YuvMatrix::Bt709);
        assert_eq!(yuv_matrix(Some("smpte170m"), 1080), YuvMatrix::Bt601);
        assert_eq!(yuv_matrix(Some("rgb"), 720), YuvMatrix::Bt709);
        assert_eq!(yuv_matrix(None, 576), YuvMatrix::Bt601);
    }

    #[test]
    fn source_primaries_and_transfer_reach_the_frame_as_a_render_reads_them() {
        let color = |primaries, transfer| {
            yuv_frame(
                YuvInput {
                    primaries,
                    transfer,
                    matrix: Some("bt2020-ncl"),
                    ..yuv_input("NV12", &[0, 8], &[4, 4])
                },
                vec![0; 12],
            )
            .unwrap()
            .format
            .color
        };
        let hdr = color(Some("bt2020"), Some("pq"));
        assert_eq!(hdr.matrix, YuvMatrix::Bt2020);
        assert_eq!(hdr.primaries, ColorPrimaries::Bt2020);
        assert_eq!(hdr.transfer, TransferFunction::Pq);
        let p3 = color(Some("smpte432"), Some("hlg"));
        assert_eq!(p3.primaries, ColorPrimaries::DisplayP3);
        assert_eq!(p3.transfer, TransferFunction::Hlg);
        for (primaries, transfer) in [
            (None, None),
            (Some("bt709"), Some("bt709")),
            (Some("bt470bg"), Some("iec61966-2-1")),
            (Some("film"), Some("linear")),
        ] {
            let sdr = color(primaries, transfer);
            assert_eq!(sdr.primaries, ColorPrimaries::Bt709, "{primaries:?}");
            assert_eq!(sdr.transfer, TransferFunction::Sdr, "{transfer:?}");
        }
    }

    #[test]
    fn tags_read_without_converting_are_warned_of_as_a_render_words_them() {
        let warning = |primaries, transfer| {
            unsupported_color(&YuvInput {
                primaries,
                transfer,
                ..yuv_input("NV12", &[0, 8], &[4, 4])
            })
        };
        for (primaries, transfer) in [
            (None, None),
            (Some("bt709"), Some("bt709")),
            (Some("bt470bg"), Some("iec61966-2-1")),
            (Some("smpte170m"), Some("smpte170m")),
            (Some("bt2020"), Some("pq")),
            (Some("smpte432"), Some("hlg")),
        ] {
            assert_eq!(
                warning(primaries, transfer),
                None,
                "{primaries:?} {transfer:?}"
            );
        }
        assert_eq!(
            warning(None, Some("linear")).as_deref(),
            Some("its `linear` transfer is read as SDR, which the renderer doesn't convert")
        );
        assert_eq!(
            warning(Some("film"), Some("linear")).as_deref(),
            Some(
                "its `linear` transfer is read as SDR and its `film` primaries are read as \
                 BT.709, which the renderer doesn't convert"
            )
        );
    }

    #[test]
    fn malformed_yuv_frames_are_errors() {
        let bad = |input: YuvInput<'_>, bytes: usize| yuv_frame(input, vec![0; bytes]).is_err();
        assert!(bad(yuv_input("YV12", &[0, 8], &[4, 4]), 12));
        assert!(bad(yuv_input("NV12", &[0], &[4]), 12), "missing plane");
        assert!(bad(yuv_input("NV12", &[0, 8], &[4, 4]), 11), "short data");
        assert!(bad(yuv_input("NV12", &[0, 8], &[3, 4]), 12), "short stride");
        assert!(bad(yuv_input("NV12", &[0, u32::MAX], &[4, 4]), 12));
        assert!(bad(
            YuvInput {
                rotation: 45,
                ..yuv_input("NV12", &[0, 8], &[4, 4])
            },
            12
        ));
        assert!(bad(
            YuvInput {
                width: 0,
                ..yuv_input("NV12", &[0, 8], &[4, 4])
            },
            12
        ));
    }
}
