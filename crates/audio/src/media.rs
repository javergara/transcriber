//! Audio from audio and video files, through AVFoundation.
use anyhow::{Context, Result, bail};
use av::audio::settings::{all_formats_keys as any, linear_pcm_keys as pcm};
use cidre::{av, cat, ns, objc::ar_pool};
use std::path::Path;

/// Decodes a file's first audio track to 16 kHz mono. `progress` gets the seconds decoded and the total, and stops
/// the decoding by returning false.
pub fn decode(path: &Path, mut progress: impl FnMut(f64, f64) -> bool) -> Result<Vec<f32>> {
    let url = ns::Url::with_fs_path_str(path.to_str().context("the file's name isn't valid text")?, false);
    let asset = av::UrlAsset::with_url(&url, None).context("can't open the file")?;
    let tracks = pollster::block_on(asset.load_tracks_with_media_type(av::MediaType::audio()))
        .map_err(|e| anyhow::anyhow!("can't open the file: {e:?}"))?;
    let Ok(track) = tracks.get(0) else { bail!("the file has no audio that macOS can read") };
    let settings = ns::Dictionary::with_keys_values(
        &[
            any::id(),
            any::sample_rate(),
            any::number_of_channels(),
            pcm::bit_depth(),
            pcm::is_float(),
            pcm::is_non_interleaved(),
        ],
        &[
            ns::Number::with_u32(cat::AudioFormat::LINEAR_PCM.0).as_id_ref(),
            ns::Number::with_f64(super::SAMPLE_RATE as f64).as_id_ref(),
            ns::Number::with_i32(1).as_id_ref(),
            ns::Number::with_i32(32).as_id_ref(),
            ns::Number::with_bool(true).as_id_ref(),
            ns::Number::with_bool(false).as_id_ref(),
        ],
    );
    let mut output = av::AssetReaderTrackOutput::with_track(&track, Some(&settings))
        .map_err(|e| anyhow::anyhow!("can't decode the file: {e:?}"))?;
    output.set_always_copies_sample_data(false);
    let mut reader = av::AssetReader::with_asset(&asset).map_err(|e| anyhow::anyhow!("can't read the file: {e:?}"))?;
    reader.add_output(&output).map_err(|e| anyhow::anyhow!("can't decode the file: {e:?}"))?;
    if !reader.start_reading().unwrap_or(false) {
        bail!("can't read the file: {:?}", reader.error());
    }
    let total = asset.duration().as_secs();
    let mut out: Vec<f32> = Vec::with_capacity((total.max(0.0) * super::SAMPLE_RATE as f64) as usize);
    loop {
        let more = ar_pool(|| -> Result<bool, String> {
            let Some(sample) = output.next_sample_buf().map_err(|e| format!("{e:?}"))? else { return Ok(false) };
            if let Some(data) = sample.data_buf() {
                let block = data.make_contiguous().map_err(|e| format!("{e:?}"))?;
                let bytes = block.as_slice().map_err(|e| format!("{e:?}"))?;
                out.extend(bytes.as_chunks::<4>().0.iter().map(|b| f32::from_ne_bytes(*b)));
            }
            Ok(true)
        })
        .map_err(|e| anyhow::anyhow!("decoding failed: {e}"))?;
        if !more {
            break;
        }
        if !progress(out.len() as f64 / super::SAMPLE_RATE as f64, total) {
            bail!("cancelled");
        }
    }
    if reader.status() == av::asset::ReaderStatus::Failed {
        bail!("can't read the whole file: {:?}", reader.error());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(path: &Path, rate: u32, channels: u16, seconds: f32) {
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut out = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..(rate as f32 * seconds) as usize {
            let s = 0.5 * (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin();
            (0..channels).for_each(|_| out.write_sample((s * 32767.0) as i16).unwrap());
        }
        out.finalize().unwrap();
    }

    #[test]
    fn any_rate_and_channels_become_what_the_models_hear() {
        let home = tempfile::tempdir().unwrap();
        for (rate, channels) in [(16_000, 1), (48_000, 2), (44_100, 1)] {
            let path = home.path().join(format!("año {rate}.wav"));
            wav(&path, rate, channels, 2.0);
            let mut told = (0.0, 0.0);
            let audio = decode(&path, |done, total| {
                told = (done, total);
                true
            })
            .unwrap();
            let seconds = audio.len() as f64 / crate::SAMPLE_RATE as f64;
            assert!((seconds - 2.0).abs() < 0.02, "{rate}: {seconds}");
            assert!((told.0 - seconds).abs() < 1e-6 && (told.1 - 2.0).abs() < 0.01, "{told:?}");
            // the same tone: it crosses zero twice in each cycle
            let middle = &audio[8000..24_000];
            let crossings = middle.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
            assert!((crossings as i64 - 880).abs() <= 4, "{rate}: {crossings}");
            let loudest = middle.iter().fold(0.0f32, |a, s| a.max(s.abs()));
            // macOS adds up the power of two channels: the same in both is 3 dB louder
            let expected = 0.5 * f32::from(channels).sqrt();
            assert!((loudest - expected).abs() < 0.02, "{rate}: {loudest}");
        }
    }

    #[test]
    fn what_has_no_sound_says_so() {
        let home = tempfile::tempdir().unwrap();
        let text = home.path().join("nota.m4a");
        std::fs::write(&text, "esto no es un audio").unwrap();
        assert!(decode(&text, |_, _| true).is_err());
        assert!(decode(&home.path().join("no-está.wav"), |_, _| true).is_err());
    }

    #[test]
    fn it_can_be_given_up() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("largo.wav");
        wav(&path, 16_000, 1, 60.0);
        let mut asked = 0;
        let e = decode(&path, |_, _| {
            asked += 1;
            false
        });
        assert_eq!((e.unwrap_err().to_string().as_str(), asked), ("cancelled", 1));
    }
}
