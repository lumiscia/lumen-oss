// Identifiers name shared shaders. Paths are relative to the including module.
macro_rules! wgsl {
    (@file $path:literal) => { include_str!($path) };
    (@file $shared:ident) => {
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/gpu/shaders/", stringify!($shared), ".wgsl"))
    };
    (@compact $source:ident) => {{
        const OUT: $crate::shader::Source<{ $source.len() }> = $crate::shader::Source::new($source);
        // A slice would keep the unused tail of the buffer in the WASM data segment.
        const BYTES: [u8; OUT.len] = *OUT.bytes.first_chunk().unwrap();
        const {
            match std::str::from_utf8(&BYTES) {
                Ok(source) => source,
                Err(_) => panic!("invalid UTF-8 in shader"),
            }
        }
    }};
    ($($part:tt),+ $(,)?) => {{
        const SOURCE: &str = concat!($(wgsl!(@file $part)),+);
        #[cfg(target_arch = "wasm32")]
        { wgsl!(@compact SOURCE) }
        #[cfg(not(target_arch = "wasm32"))]
        SOURCE
    }};
}

#[cfg(any(target_arch = "wasm32", test))]
/// Built-in shader source with line comments removed at compile time.
pub(super) struct Source<const N: usize> {
    pub(super) bytes: [u8; N],
    pub(super) len: usize,
}

#[cfg(any(target_arch = "wasm32", test))]
impl<const N: usize> Source<N> {
    pub(super) const fn new(source: &str) -> Self {
        let mut out = Self {
            bytes: [0; N],
            len: 0,
        };
        let mut input = source.as_bytes();
        let mut comment = false;
        while let [byte, rest @ ..] = input {
            match input {
                [b'/', b'/', ..] => comment = true,
                [b'\n' | b'\r' | 11 | 12, ..]
                | [0xc2, 0x85, ..]
                | [0xe2, 0x80, 0xa8 | 0xa9, ..] => comment = false,
                // Keep block comments verbatim, including any nested comment markers.
                [b'/', b'*', ..] if !comment => {
                    out.bytes = *source.as_bytes().first_chunk::<N>().unwrap();
                    out.len = N;
                    break;
                }
                _ => {}
            }
            if !comment {
                out.bytes[out.len] = *byte;
                out.len += 1;
            }
            input = rest;
        }
        out
    }
}

#[test]
fn comments_leave_wgsl_tokens_and_line_numbers_intact() {
    const RAW: &str = "// θ\r\nlet x = a / b; // ratio\n// end";
    assert_eq!(wgsl!(@compact RAW), "\r\nlet x = a / b; \n");
    const BLOCK: &str = "/* // */ let x = 1;";
    assert_eq!(wgsl!(@compact BLOCK), BLOCK);
}
