use crunch_core::{Category, Format};

pub fn handles(from: Format, to: Format) -> bool {
    match (from.category(), to) {
        (Category::Video, Format::Gif) => true,
        (Category::Image, to) => from == Format::Gif && video_output(to),
        (Category::Video, to) => video_output(to) || audio_output(to),
        (Category::Audio, to) => reads_audio(from) && audio_output(to),
        _ => false,
    }
}

#[must_use]
pub fn ffmpeg_arguments(to: Format) -> &'static [&'static str] {
    match to {
        Format::Webm => &[
            "-c:v",
            "libvpx",
            "-deadline",
            "realtime",
            "-cpu-used",
            "8",
            "-c:a",
            "libvorbis",
        ],
        Format::Weba => &["-vn", "-c:a", "libopus", "-f", "webm"],
        Format::M2ts => &["-f", "mpegts"],
        Format::ThreeGp | Format::ThreeG2 => &["-c:v", "libx264", "-c:a", "aac"],
        Format::Mpeg => &["-r", "25"],
        _ => &[],
    }
}

fn reads_audio(from: Format) -> bool {
    !matches!(from, Format::Sf2 | Format::Sfark)
}

fn video_output(to: Format) -> bool {
    matches!(
        to,
        Format::ThreeG2
            | Format::ThreeGp
            | Format::Avi
            | Format::Flv
            | Format::M2ts
            | Format::M4v
            | Format::Mkv
            | Format::Mov
            | Format::Mp4
            | Format::Mpeg
            | Format::Ogg
            | Format::Ogv
            | Format::Swf
            | Format::Ts
            | Format::Vob
            | Format::Webm
            | Format::Wmv
    )
}

fn audio_output(to: Format) -> bool {
    matches!(
        to,
        Format::Aac
            | Format::Ac3
            | Format::Aiff
            | Format::Au
            | Format::Caf
            | Format::Flac
            | Format::M4a
            | Format::M4b
            | Format::Mp3
            | Format::Oga
            | Format::Opus
            | Format::Voc
            | Format::Wav
            | Format::Weba
            | Format::Wma
    )
}
