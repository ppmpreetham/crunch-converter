use std::io::{Cursor, ErrorKind};

use crunch_core::{BoxError, Format};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use super::Pcm;

pub fn decode(input: &[u8], from: Format) -> Result<Pcm, BoxError> {
    let stream = MediaSourceStream::new(
        Box::new(Cursor::new(input.to_vec())),
        MediaSourceStreamOptions::default(),
    );
    let mut format = symphonia::default::get_probe().probe(
        Hint::new().with_extension(from.extension()),
        stream,
        FormatOptions::default(),
        MetadataOptions::default(),
    )?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or("the file has no audio track")?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(
        track
            .codec_params
            .as_ref()
            .and_then(|parameters| parameters.audio())
            .ok_or("the audio track has no codec parameters")?,
        &AudioDecoderOptions::default(),
    )?;
    let mut pcm = Pcm {
        rate: 0,
        channels: 0,
        samples: Vec::new(),
    };
    while let Some(packet) = end_on_eof(format.next_packet())? {
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buffer) => {
                pcm.rate = buffer.spec().rate();
                pcm.channels = u16::try_from(buffer.spec().channels().count())?;
                let start = pcm.samples.len();
                pcm.samples.resize(start + buffer.samples_interleaved(), 0);
                buffer.copy_to_slice_interleaved(&mut pcm.samples[start..]);
            }
            Err(Error::DecodeError(_)) => {}
            Err(error) => return Err(error.into()),
        }
    }
    if pcm.samples.is_empty() {
        return Err("the audio track has no samples".into());
    }
    Ok(pcm)
}

fn end_on_eof<T>(next: Result<Option<T>, Error>) -> Result<Option<T>, Error> {
    match next {
        Err(Error::IoError(error)) if error.kind() == ErrorKind::UnexpectedEof => Ok(None),
        other => other,
    }
}
