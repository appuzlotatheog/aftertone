use crate::{
    audio::decode,
    media::{error, Result},
};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::Duration,
};

/// Compare independently decoded windows. Remove DC and compare normalized dot products.
/// A coarse search across 60 ms is refined at sample resolution.
pub fn alignment(
    fallback: &Path,
    incoming: &Path,
    duration_a: f64,
    duration_b: f64,
) -> Result<i32> {
    if (duration_a - duration_b).abs() > 0.12 || duration_a.min(duration_b) < 3.0 {
        return Err("Recordings have different durations".into());
    }
    const RATE: u32 = 48_000;
    const SEARCH: i32 = 2880;
    const WINDOW: usize = 6144;
    let mut offsets = Vec::new();
    for center in [0.55, duration_a * 0.40, duration_a * 0.72] {
        let a: Vec<_> = decode(fallback, RATE, 1, center)?.0.take(WINDOW).collect();
        let b: Vec<_> = decode(incoming, RATE, 1, center - SEARCH as f64 / RATE as f64)?
            .0
            .take(WINDOW + 2 * SEARCH as usize)
            .collect();
        if a.len() != WINDOW || b.len() != WINDOW + 2 * SEARCH as usize {
            return Err("Insufficient alignment data".into());
        }
        let compare = |delta: i32| {
            let slice = &b[(delta + SEARCH) as usize..][..WINDOW];
            correlation(&a, slice, 8)
        };
        let (coarse, _) = (-SEARCH..=SEARCH)
            .step_by(8)
            .map(|i| (i, compare(i)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or("No alignment samples")?;
        let (best, score) = ((coarse - 8).max(-SEARCH)..=(coarse + 8).min(SEARCH))
            .map(|i| (i, correlation(&a, &b[(i + SEARCH) as usize..][..WINDOW], 2)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or("No alignment samples")?;
        let competing = (-SEARCH..=SEARCH)
            .step_by(8)
            .filter(|i| (i - best).abs() > 84)
            .map(compare)
            .fold(-1.0_f64, f64::max);
        let incoming_window = &b[(best + SEARCH) as usize..][..WINDOW];
        let energy = |samples: &[f32]| {
            samples
                .iter()
                .map(|sample| (*sample as f64).powi(2))
                .sum::<f64>()
        };
        let gain = (energy(incoming_window) / energy(&a)).sqrt();
        if score < 0.94 || score - competing < 0.025 || !(0.78..=1.28).contains(&gain) {
            return Err("Waveform alignment is ambiguous".into());
        }
        offsets.push(best);
    }
    if offsets
        .iter()
        .any(|offset| (offset - offsets[0]).abs() > 24)
    {
        return Err("Alignment changes throughout the recording".into());
    }
    Ok(offsets.iter().sum::<i32>() / offsets.len() as i32)
}
fn correlation(a: &[f32], b: &[f32], step: usize) -> f64 {
    let (mut sum_a, mut sum_b, mut aa, mut bb, mut ab, mut count) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for (&a, &b) in a.iter().zip(b).step_by(step) {
        let (a, b) = (a as f64, b as f64);
        sum_a += a;
        sum_b += b;
        aa += a * a;
        bb += b * b;
        ab += a * b;
        count += 1.0;
    }
    let power = (aa - sum_a * sum_a / count) * (bb - sum_b * sum_b / count);
    if power < 0.000_01 {
        return 0.0;
    }
    (ab - sum_a * sum_b / count) / power.sqrt()
}

pub fn simulated_copy(
    source: &Path,
    target: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<()> {
    let mut input = File::open(source).map_err(error)?;
    let total = input.metadata().map_err(error)?.len();
    let partial = target.with_extension("part");
    let mut output = File::options()
        .write(true)
        .create_new(true)
        .open(&partial)
        .map_err(error)?;
    let result = (|| {
        let mut buffer = [0; 65_536];
        let mut copied = 0;
        loop {
            if cancel.load(Relaxed) {
                return Err("Cancelled".into());
            }
            let n = input.read(&mut buffer).map_err(error)?;
            if n == 0 {
                break;
            }
            output.write_all(&buffer[..n]).map_err(error)?;
            copied += n as u64;
            progress(copied, total);
            std::thread::sleep(Duration::from_millis(35));
        }
        output.sync_all().map_err(error)?;
        drop(output);
        std::fs::rename(&partial, target).map_err(error)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(partial);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::inspect;
    #[test]
    fn accepts_same_master_and_rejects_other_versions() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/audio");
        let a = root.join("atlas.mp3");
        let b = root.join("atlas.flac");
        let duration = |path: &Path| inspect(path).unwrap().duration;
        assert!(alignment(&a, &b, duration(&a), duration(&b)).unwrap().abs() < 100);
        for wrong in [
            "leading-silence.flac",
            "short-edit.flac",
            "alternate.flac",
            "corrupted.flac",
        ] {
            let file = root.join(wrong);
            assert!(
                alignment(&a, &file, duration(&a), duration(&b)).is_err(),
                "{wrong}"
            );
        }
    }
    #[test]
    fn cancelled_copy_leaves_no_partial() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/audio");
        let dest =
            std::env::temp_dir().join(format!("aftertone-cancel-{}.flac", std::process::id()));
        assert!(simulated_copy(
            &root.join("atlas.flac"),
            &dest,
            &AtomicBool::new(true),
            |_, _| {}
        )
        .is_err());
        assert!(!dest.with_extension("part").exists());
    }
}
