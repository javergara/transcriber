//! Microphones.
use crate::{Resampler, Sink};
use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};

#[derive(Debug, Clone, PartialEq)]
pub struct Microphone {
    pub id: String,
    pub name: String,
}

pub fn list() -> Vec<Microphone> {
    let Ok(devices) = cpal::default_host().input_devices() else { return vec![] };
    devices
        .filter_map(|d| {
            Some(Microphone { id: d.id().ok()?.to_string(), name: d.description().ok()?.name().to_string() })
        })
        .collect()
}

/// Captures until dropped.
pub struct MicCapture(#[allow(dead_code)] cpal::Stream);

/// Listens to a microphone, or to the default one if it's `None` or gone.
pub fn capture(id: Option<&str>, sink: Sink) -> Result<MicCapture> {
    let host = cpal::default_host();
    let device = id
        .and_then(|id| host.device_by_id(&id.parse().ok()?))
        .or_else(|| host.default_input_device())
        .context("no microphone")?;
    let config = device.default_input_config()?;
    let stream = match config.sample_format() {
        SampleFormat::F32 => open::<f32>(&device, &config, sink),
        SampleFormat::I16 => open::<i16>(&device, &config, sink),
        SampleFormat::I32 => open::<i32>(&device, &config, sink),
        other => bail!("unsupported microphone format {other}"),
    }?;
    stream.play()?;
    Ok(MicCapture(stream))
}

fn open<T>(device: &cpal::Device, config: &cpal::SupportedStreamConfig, mut sink: Sink) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels());
    let mut resampler = Resampler::new(f64::from(config.sample_rate()));
    let on_audio = move |data: &[T], _: &_| {
        let mono: Vec<f32> = data
            .chunks(channels)
            .map(|f| f.iter().map(|&s| f32::from_sample(s)).sum::<f32>() / channels as f32)
            .collect();
        sink(resampler.push(&mono));
    };
    Ok(device.build_input_stream(config.config(), on_audio, |e| eprintln!("microphone: {e}"), None)?)
}
