//! What other apps play, through Core Audio process taps. They go on being heard as usual.
use crate::{Resampler, Sink};
use anyhow::{Context, Result, anyhow};
use ca::{aggregate_device_keys as agg, sub_device_keys as sub};
use cidre::{cat, cf, core_audio as ca, ns, os};
use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication};
use std::collections::BTreeMap;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub bundle_id: String,
    pub name: String,
    /// Playing something now.
    pub playing: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// Everything but this app.
    System,
    /// One app, by bundle id, with all its helper processes.
    App(String),
}

unsafe extern "C" {
    /// The app a helper process works for: Chrome for its audio service, Safari for WebKit's. Not in the SDK's
    /// headers, but what Activity Monitor groups by; there is no public equivalent.
    fn responsibility_get_pid_responsible_for_pid(pid: i32) -> i32;
}

/// The regular app that a process belongs to.
pub(crate) fn owner(pid: i32) -> Option<(String, String)> {
    // SAFETY: takes and returns plain process ids; returns -1 for one it doesn't know.
    let responsible = unsafe { responsibility_get_pid_responsible_for_pid(pid) };
    [responsible, pid].into_iter().filter(|&p| p > 0).find_map(|p| {
        let app = NSRunningApplication::runningApplicationWithProcessIdentifier(p)?;
        if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
            return None;
        }
        Some((app.bundleIdentifier()?.to_string(), app.localizedName()?.to_string()))
    })
}

/// Apps that can be listened to: the ones with an audio connection open, those playing first.
pub fn list() -> Vec<App> {
    let me = std::process::id() as i32;
    let all = ca::System::processes().unwrap_or_default();
    by_app(all.iter().filter_map(|p| {
        let (bundle_id, name) = p.pid().ok().filter(|&pid| pid != me).and_then(owner)?;
        Some((bundle_id, name, p.is_running_output().unwrap_or(false)))
    }))
}

/// One app for all of its processes: it plays if any of them does.
fn by_app(processes: impl Iterator<Item = (String, String, bool)>) -> Vec<App> {
    let mut apps: BTreeMap<String, App> = BTreeMap::new();
    for (bundle_id, name, playing) in processes {
        apps.entry(bundle_id.clone()).or_insert(App { bundle_id, name, playing: false }).playing |= playing;
    }
    let mut apps: Vec<App> = apps.into_values().collect();
    apps.sort_by_key(|a| (!a.playing, a.name.to_lowercase()));
    apps
}

/// The audio processes to include (or, for the whole system, to leave out).
fn processes(target: &Target) -> Vec<u32> {
    let me = std::process::id() as i32;
    let wanted = |pid: i32| match target {
        Target::System => pid == me,
        Target::App(id) => owner(pid).is_some_and(|(b, _)| b == *id),
    };
    let all = ca::System::processes().unwrap_or_default();
    let mut ids: Vec<u32> = all.iter().filter(|p| p.pid().is_ok_and(wanted)).map(|p| p.0.0).collect();
    ids.sort_unstable();
    ids
}

/// Captures until dropped.
pub struct AppCapture {
    stop: Option<Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for AppCapture {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Listens to an app or to the whole system. The tap follows the app's processes as they come and go.
pub fn capture(target: Target, sink: Sink) -> Result<AppCapture> {
    let (stop, stopped) = channel::<()>();
    let (ready, started) = channel();
    let thread = std::thread::Builder::new().name("app-audio".into()).spawn(move || {
        let mut ctx = Box::new(Context_ { sink, resampler: Resampler::new(48_000.0), rate: 48_000.0 });
        let mut ready = Some(ready);
        let mut ids = processes(&target);
        loop {
            let tapped = match ids.is_empty() && target != Target::System {
                true => None, // the app has no audio open yet
                false => match Tap::start(&target, &ids, &mut ctx) {
                    Ok(t) => Some(t),
                    Err(e) => {
                        match ready.take() {
                            Some(r) => drop(r.send(Err(e))),
                            None => eprintln!("app audio: {e:#}"),
                        }
                        return;
                    }
                },
            };
            if let Some(r) = ready.take() {
                let _ = r.send(Ok(()));
            }
            let device = ca::System::default_output_device().map(|d| d.0.0).ok();
            loop {
                if !matches!(stopped.recv_timeout(Duration::from_secs(1)), Err(RecvTimeoutError::Timeout)) {
                    return;
                }
                let now = processes(&target);
                if now != ids || ca::System::default_output_device().map(|d| d.0.0).ok() != device {
                    ids = now;
                    break;
                }
            }
            drop(tapped);
        }
    })?;
    started.recv().context("audio thread ended")??;
    Ok(AppCapture { stop: Some(stop), thread: Some(thread) })
}

struct Context_ {
    sink: Sink,
    resampler: Resampler,
    rate: f64,
}

extern "C" fn on_audio(
    _: ca::Device,
    _: &cat::AudioTimeStamp,
    input: &cat::AudioBufList<1>,
    _: &cat::AudioTimeStamp,
    _: &mut cat::AudioBufList<1>,
    _: &cat::AudioTimeStamp,
    ctx: Option<&mut Context_>,
) -> os::Status {
    let buffer = &input.buffers[0];
    if let (Some(ctx), false) = (ctx, buffer.data.is_null()) {
        // SAFETY: Core Audio keeps the buffer alive during the callback, and a mono tap's format is packed f32.
        let pcm = unsafe { std::slice::from_raw_parts(buffer.data as *const f32, buffer.data_bytes_size as usize / 4) };
        (ctx.sink)(ctx.resampler.push(pcm));
    }
    Default::default()
}

/// A running tap. Fields drop in order: the device stops before its tap goes.
struct Tap {
    _running: Box<dyn std::any::Any>,
    _tap: Box<dyn std::any::Any>,
}

impl Tap {
    fn start(target: &Target, ids: &[u32], ctx: &mut Box<Context_>) -> Result<Self> {
        let failed = |what: &'static str| move |e: os::Error| anyhow!("{what}: {e:?}");
        let numbers: Vec<_> = ids.iter().map(|&i| ns::Number::with_u32(i)).collect();
        let list = ns::Array::from_slice_retained(&numbers);
        let mut desc = match target {
            Target::System => ca::TapDesc::with_mono_global_tap_excluding_processes(&list),
            Target::App(_) => ca::TapDesc::with_mono_mixdown_of_processes(&list),
        };
        desc.set_private(true);
        let tap = desc.create_process_tap().map_err(failed("creating the tap"))?;
        let rate = tap.asbd().map_err(failed("reading the tap's format"))?.sample_rate;
        if rate != ctx.rate {
            (ctx.rate, ctx.resampler) = (rate, Resampler::new(rate));
        }
        let uid = tap.uid().map_err(failed("reading the tap's id"))?;
        let sub_tap = cf::DictionaryOf::with_keys_values(&[sub::uid()], &[uid.as_type_ref()]);
        let config = cf::DictionaryOf::with_keys_values(
            &[agg::is_private(), agg::tap_auto_start(), agg::name(), agg::uid(), agg::tap_list()],
            &[
                cf::Boolean::value_true().as_type_ref(),
                cf::Boolean::value_true(),
                cf::str!(c"Transcriber"),
                &cf::Uuid::new().to_cf_string(),
                &cf::ArrayOf::from_slice(&[sub_tap.as_ref()]),
            ],
        );
        let device = ca::AggregateDevice::with_desc(&config).map_err(failed("creating the capture device"))?;
        let proc_id = device.create_io_proc_id(on_audio, Some(&mut **ctx)).map_err(failed("attaching to the tap"))?;
        let running = ca::device_start(device, Some(proc_id)).map_err(failed("starting the capture"))?;
        Ok(Self { _running: Box::new(running), _tap: Box::new(tap) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_is_listed_once_and_those_playing_go_first() {
        let process = |id: &str, name: &str, playing| (id.to_owned(), name.to_owned(), playing);
        let all = [
            process("com.zed", "Zed", false),
            process("com.google.Chrome", "Google Chrome", false),
            process("com.google.Chrome", "Google Chrome", true),
            process("com.google.Chrome", "Google Chrome", false),
            process("com.ableton", "ableton", false),
            process("com.tinyspeck.slackmacgap", "Slack", true),
        ];
        let apps = by_app(all.into_iter());
        let shown: Vec<_> = apps.iter().map(|a| (a.name.as_str(), a.playing)).collect();
        assert_eq!(shown, [("Google Chrome", true), ("Slack", true), ("ableton", false), ("Zed", false)]);
    }
}
