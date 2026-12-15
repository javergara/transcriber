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
