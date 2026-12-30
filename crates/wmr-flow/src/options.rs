//! Encoder options a flow brings along. FFmpeg can do far more than encode: open other files and addresses, write to
//! several places, load plug-ins. So only what is on these lists passes; anything else refuses the whole flow.

const PLAIN: &[&str] = &[
    "-crf",
    "-qp",
    "-cq",
    "-q:v",
    "-q:a",
    "-b:v",
    "-b:a",
    "-maxrate",
    "-bufsize",
    "-g",
    "-keyint_min",
    "-bf",
    "-refs",
    "-preset",
    "-tune",
    "-profile:v",
    "-level",
    "-level:v",
    "-pix_fmt",
    "-r",
    "-ac",
    "-ar",
    "-vbr",
    "-rc",
    "-compression_level",
    "-spatial-aq",
    "-temporal-aq",
    "-aq-mode",
    "-rc-lookahead",
    "-look_ahead",
    "-quality",
    "-usage",
    "-tier",
    "-row-mt",
    "-cpu-used",
    "-deadline",
    "-color_primaries",
    "-color_trc",
    "-colorspace",
    "-color_range",
    "-fps_mode",
    "-aspect",
    "-cutoff",
    "-application",
    "-frame_duration",
];

const VIDEO: &[&str] = &[
    "copy",
    "libx264",
    "libx265",
    "libsvtav1",
    "libaom-av1",
    "librav1e",
    "libvpx-vp9",
    "hevc_videotoolbox",
    "h264_videotoolbox",
    "hevc_nvenc",
    "h264_nvenc",
    "av1_nvenc",
    "hevc_qsv",
    "h264_qsv",
    "av1_qsv",
    "hevc_amf",
    "h264_amf",
    "av1_amf",
    "ffv1",
    "mpeg4",
    "mpeg2video",
];

const SOUND: &[&str] =
    &["copy", "aac", "libfdk_aac", "aac_at", "libopus", "libmp3lame", "ac3", "eac3", "flac", "alac", "libvorbis"];

const FILTERS: &[&str] = &[
    "scale",
    "yadif",
    "bwdif",
    "crop",
    "fps",
    "format",
    "hqdn3d",
    "nlmeans",
    "unsharp",
    "transpose",
    "hflip",
    "vflip",
    "setsar",
    "setdar",
    "pad",
    "tonemap",
    "zscale",
    "deblock",
    "deband",
    "gradfun",
    "loudnorm",
    "dynaudnorm",
    "volume",
    "aresample",
    "aformat",
    "pan",
    "eq",
];

/// What may stand in `-x265-params` and the like. Their other options include ones that name files.
const ENCODER: &[&str] = &[
    "crf",
    "qp",
    "bitrate",
    "preset",
    "tune",
    "aq-mode",
    "aq-strength",
    "psy-rd",
    "psy-rdoq",
    "rd",
    "rdoq-level",
    "rskip",
    "ref",
    "bframes",
    "b-adapt",
    "b-intra",
    "me",
    "subme",
    "merange",
    "max-merge",
    "limit-refs",
    "limit-modes",
    "limit-tu",
    "rect",
    "amp",
    "sao",
    "deblock",
    "no-sao",
    "no-strong-intra-smoothing",
    "strong-intra-smoothing",
    "keyint",
    "min-keyint",
    "scenecut",
    "open-gop",
    "no-open-gop",
    "rc-lookahead",
    "vbv-maxrate",
    "vbv-bufsize",
    "ctu",
    "qcomp",
    "cutree",
    "no-cutree",
    "weightb",
    "weightp",
    "trellis",
    "colorprim",
    "transfer",
    "colormatrix",
    "range",
    "hdr10",
    "hdr10-opt",
    "repeat-headers",
    "chromaloc",
    "level-idc",
    "high-tier",
    "pools",
    "threads",
    "film-grain",
    "film-grain-denoise",
    "enable-qm",
    "qm-min",
    "qm-max",
    "scd",
    "lp",
    "variance-boost-strength",
    "enable-variance-boost",
    "sharpness",
    "tile-columns",
    "tile-rows",
    "fast-decode",
    "input-depth",
    "master-display",
    "max-cll",
    "8x8dct",
    "cabac",
    "mixed-refs",
    "fast-pskip",
    "chroma-qp-offset",
];

/// Why these can't be used. Empty when they can.
pub fn problems(options: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    if options.is_empty() || options.len() > 100 {
        return vec!["Its own options are none, or far too many".into()];
    }
    let mut it = options.iter();
    while let Some(k) = it.next() {
        let shown = |s: &str| wmr_core::text::printable(s).chars().take(60).collect::<String>();
        let Some(v) = it.next() else {
            out.push(format!("“{}” has no value", shown(k)));
            break;
        };
        // A value that begins with a dash could be taken for the next option.
        let tidy = !v.is_empty() && v.len() <= 1000 && v.is_ascii() && !v.contains(['\\', '\n', '\r', '\0']);
        let ok = tidy
            && match k.as_str() {
                "-c:v" => VIDEO.contains(&v.as_str()),
                "-c:a" => SOUND.contains(&v.as_str()),
                "-vf" | "-af" => filters(v),
                "-x264-params" | "-x265-params" | "-svtav1-params" => encoder(v),
                k if PLAIN.contains(&k) => {
                    let v = v.strip_prefix('-').filter(|r| r.starts_with(|c: char| c.is_ascii_digit())).unwrap_or(v);
                    !v.starts_with('-') && v.chars().all(|c| c.is_ascii_alphanumeric() || "._:+-".contains(c))
                        || rate(v)
                }
                _ => false,
            };
        if !ok {
            out.push(format!("“{} {}” isn't among the options a recipe may use", shown(k), shown(v)));
        }
    }
    out
}

/// `24000/1001`
fn rate(v: &str) -> bool {
    v.split_once('/')
        .is_some_and(|(a, b)| [a, b].iter().all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())))
}

/// Filters in a row, without links between them: `yadif,scale=1280:-2`.
fn filters(v: &str) -> bool {
    // `/option=file` reads an option from a file, so a slash is only let through as a division.
    let b = v.as_bytes();
    let part = |c: Option<&u8>| c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == b')' || *c == b'(');
    let slashes = b.iter().enumerate().all(|(i, c)| *c != b'/' || (i > 0 && part(b.get(i - 1)) && part(b.get(i + 1))));
    if !slashes || v.contains(['[', ']', ';', '"', '@', '~', '%', '$', '`', '<', '>']) {
        return false;
    }
    // A comma within quotes or brackets belongs to a sum, such as min(1280,iw).
    let (mut deep, mut quoted, mut start, mut parts) = (0i32, false, 0, Vec::new());
    for (i, c) in v.char_indices() {
        match c {
            '\'' => quoted = !quoted,
            '(' if !quoted => deep += 1,
            ')' if !quoted => deep -= 1,
            ',' if !quoted && deep == 0 => {
                parts.push(&v[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        if deep < 0 {
            return false;
        }
    }
    parts.push(&v[start..]);
    // Outside quotes FFmpeg takes any comma for the next filter, so one within brackets alone isn't clear enough.
    let clear = |p: &str| {
        let bare: String = p.split('\'').step_by(2).collect();
        !bare.contains(',')
    };
    !quoted
        && deep == 0
        && parts.iter().all(|p| {
            let name = p.split('=').next().unwrap_or("").trim();
            FILTERS.contains(&name) && clear(p) && !p.to_lowercase().contains("file")
        })
}

/// `aq-mode=3:psy-rd=1.0`
fn encoder(v: &str) -> bool {
    v.split(':').all(|o| {
        let (k, x) = o.split_once('=').unwrap_or((o, "1"));
        ENCODER.contains(&k.replace('_', "-").as_str())
            && !x.is_empty()
            && x.chars().all(|c| c.is_ascii_alphanumeric() || ".,-+()".contains(c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good(s: &str) -> bool {
        problems(&s.split(' ').map(str::to_owned).collect::<Vec<_>>()).is_empty()
    }

    #[test]
    fn lets_encoding_through_and_nothing_else() {
        for s in [
            "-c:v libx265 -crf 20 -preset slow -x265-params aq-mode=3:psy-rd=1.0",
            "-c:v libx264 -vf yadif,scale=1280:-2 -c:a aac -b:a 160k",
            "-c:v libsvtav1 -vf scale=w='min(1920,iw)':h=-2 -g 240 -r 24000/1001",
            "-c:v copy -c:a flac -af loudnorm=I=-16",
        ] {
            assert!(good(s), "{s}: {:?}", problems(&s.split(' ').map(str::to_owned).collect::<Vec<_>>()));
        }
        for s in [
            "-i /etc/passwd",
            "-c:v libx264 /tmp/second.mkv -y",
            "-f tee",
            "-vf movie=/etc/hosts",
            "-vf scale=1:1,movie=a.mkv",
            "-vf subtitles=x.srt",
            "-vf lut3d=file=a.cube",
            "-vf scale=/w=secret.txt",
            "-vf scale=min(1,movie=a)",
            "-vf format=yuv420p[a];[a]movie=x",
            "-vf zmq",
            "-x265-params csv=out.csv",
            "-x265-params analysis-save=x",
            "-x265-params crf=20:recon=a.yuv",
            "-x264-params stats=/tmp/a",
            "-passlogfile a",
            "-report 1",
            "-attach /etc/passwd",
            "-/vf a.txt",
            "-c:v h264_v4l2m2m",
            "-crf -y",
            "-crf",
            "-map 0",
            "-protocol_whitelist file,http",
            "-metadata a=b",
            "-dump_attachment:t a",
            "-preset ../../x",
        ] {
            assert!(!good(s), "{s} was let through");
        }
        assert!(!problems(&[]).is_empty());
        assert!(!problems(&["-crf".into(), "20\n-i x".into()]).is_empty());
    }
}
