//! How fast transcription goes on this Mac, and what it takes.
use std::time::Instant;
use transcriber_engine::recogniser::{Benchmark, Recognise};

/// 25 s of English, from FLEURS (CC BY 4.0).
const CLIP: &[u8] = include_bytes!("../assets/bench.wav");

/// The processor time this app has used, in seconds.
fn cpu_seconds() -> f64 {
    // SAFETY: an all-zero rusage is valid, and the call only writes to it.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    };
    let seconds = |t: libc::timeval| t.tv_sec as f64 + f64::from(t.tv_usec) / 1e6;
    seconds(usage.ru_utime) + seconds(usage.ru_stime)
}

/// The memory this app takes, as Activity Monitor counts it (the GPU's included: it is the same memory).
pub fn memory() -> u64 {
    // SAFETY: an all-zero rusage_info_v4 is valid, and the call writes one of them, as the flavour says.
    unsafe {
        let mut info: libc::rusage_info_v4 = std::mem::zeroed();
        let to = (&raw mut info).cast::<libc::rusage_info_t>();
        libc::proc_pid_rusage(std::process::id() as i32, libc::RUSAGE_INFO_V4, to);
        info.ri_phys_footprint
    }
}

/// Processor use, sampled about once a second.
pub struct Load {
    at: Instant,
    cpu: f64,
    /// 1.0 is one core.
    pub share: f64,
}

impl Load {
    pub fn new() -> Self {
        Self { at: Instant::now(), cpu: cpu_seconds(), share: 0.0 }
    }

    /// Returns whether there's a new figure.
    pub fn sample(&mut self) -> bool {
        let elapsed = self.at.elapsed().as_secs_f64();
        if elapsed < 1.0 {
            return false;
        }
        let cpu = cpu_seconds();
        self.share = (cpu - self.cpu) / elapsed;
        (self.at, self.cpu) = (Instant::now(), cpu);
        true
    }
}

/// Times the clip with a model.
pub fn run(recogniser: &dyn Recognise) -> anyhow::Result<Benchmark> {
    let clip = hound::WavReader::new(CLIP)?.into_samples::<i16>();
    let clip: Vec<f32> = clip.map(|s| s.map(|s| f32::from(s) / 32768.0)).collect::<Result<_, _>>()?;
    recogniser.benchmark(&clip)
}
