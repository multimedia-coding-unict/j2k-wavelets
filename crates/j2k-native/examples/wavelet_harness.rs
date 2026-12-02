// SPDX-License-Identifier: MIT OR Apache-2.0

//! Encode PNG inputs and export the JPEG 2000 encoder's wavelet coefficients.

use std::collections::HashSet;
use std::env;
use std::error::Error;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use image::{codecs::png, ImageEncoder as _, ImageFormat};
use j2k_native::{
    CpuOnlyJ2kEncodeStageAccelerator, DecodeSettings, EncodeOptions, Image,
    J2kEncodeStageAccelerator,
};
use serde_json::json;

#[path = "wavelet_harness/pyramid.rs"]
mod pyramid;
use pyramid::{write_json, Pyramid};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const USAGE: &str = "\
Usage: harness/run_harness.sh [--out DIR] [--mode 53|53d|97|sweep | --sweep]
                              [--scale S] [--levels N] [--no-mct]
                              [--timing-runs N] INPUT...

Encode PNG files as classic JPEG 2000 and export wavelet pyramids before and
after quantization, plus a difference map. Directories are searched for PNGs.
Mode 53d uses the 5/3 transform with deadzone quantization. --scale sets the
quantization scale for 53d or 97 (default: 1).
--timing-runs takes the median of N CPU encode and decode timings (default: 1).
Defaults: --out results --mode 53 --levels 5, with the color transform enabled.
";

#[derive(Clone, Copy)]
enum Mode {
    Reversible,
    ReversibleDeadzone,
    Irreversible,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Reversible => "53",
            Self::ReversibleDeadzone => "53d",
            Self::Irreversible => "97",
        }
    }

    fn transform(self) -> &'static str {
        match self {
            Self::Reversible | Self::ReversibleDeadzone => "5/3",
            Self::Irreversible => "9/7",
        }
    }
}

struct Args {
    out: PathBuf,
    modes: &'static [Mode],
    levels: u8,
    scale: Option<f32>,
    use_mct: bool,
    timing_runs: NonZeroUsize,
    inputs: Vec<PathBuf>,
}

impl Args {
    fn parse() -> Result<Option<Self>> {
        let defaults = EncodeOptions::default();
        let mut args = Self {
            out: "results".into(),
            modes: &[Mode::Reversible],
            levels: defaults.num_decomposition_levels,
            scale: None,
            use_mct: defaults.use_mct,
            timing_runs: NonZeroUsize::MIN,
            inputs: Vec::new(),
        };
        let mut raw = env::args_os().skip(1);
        while let Some(arg) = raw.next() {
            let mut value = || {
                raw.next()
                    .ok_or_else(|| format!("{} needs a value", arg.display()))
            };
            match arg.to_str() {
                Some("-h" | "--help") => return Ok(None),
                Some("--out") => args.out = value()?.into(),
                Some("--levels") => {
                    args.levels = value()?
                        .to_str()
                        .and_then(|n| n.parse().ok())
                        .ok_or("--levels needs an integer in 0..=255")?;
                }
                Some("--scale") => {
                    args.scale = Some(
                        value()?
                            .to_str()
                            .and_then(|n| n.parse::<f32>().ok())
                            .filter(|&n| n.is_finite() && n > 0.0)
                            .ok_or("--scale needs a finite, positive number")?,
                    );
                }
                Some("--mode") => {
                    args.modes = match value()?.to_str() {
                        Some("53") => &[Mode::Reversible],
                        Some("53d") => &[Mode::ReversibleDeadzone],
                        Some("97") => &[Mode::Irreversible],
                        Some("sweep") => &[Mode::Reversible, Mode::Irreversible],
                        _ => return Err("--mode must be 53, 53d, 97, or sweep".into()),
                    };
                }
                Some("--sweep") => args.modes = &[Mode::Reversible, Mode::Irreversible],
                Some("--no-mct") => args.use_mct = false,
                Some("--timing-runs") => {
                    args.timing_runs = value()?
                        .to_str()
                        .and_then(|n| n.parse().ok())
                        .ok_or("--timing-runs needs a positive integer")?;
                }
                Some("--") => {
                    args.inputs.extend(raw.map(PathBuf::from));
                    break;
                }
                Some(flag) if flag.starts_with('-') => {
                    return Err(format!("unknown option {flag}").into());
                }
                _ => args.inputs.push(arg.into()),
            }
        }
        if args.inputs.is_empty() {
            return Err("give at least one PNG file or directory (see --help)".into());
        }
        if args.scale.is_some() && matches!(args.modes, [Mode::Reversible]) {
            return Err("--scale requires 53d, 97, or sweep mode".into());
        }
        Ok(Some(args))
    }
}

fn collect_pngs(path: &Path, out: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if path == out {
        return Ok(());
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            collect_pngs(&path, out, files)?;
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            files.push(path);
        }
    }
    Ok(())
}

fn input_jobs(input: &Path, out: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
    let path = input.canonicalize()?;
    if path.is_file() {
        return Ok(Vec::from([(path, out.join(image_stem(input)?))]));
    }
    let folder = path.file_name().ok_or("input directory has no name")?;
    let mut files = Vec::new();
    collect_pngs(&path, out, &mut files)?;
    if files.is_empty() {
        return Err("no PNG files found".into());
    }
    files.sort();
    files
        .into_iter()
        .map(|file| {
            let relative = file.strip_prefix(&path)?;
            let destination = out
                .join(folder)
                .join(relative.with_file_name(image_stem(relative)?));
            Ok((file, destination))
        })
        .collect()
}

fn image_stem(path: &Path) -> Result<&OsStr> {
    path.file_stem()
        .filter(|stem| Path::new(stem).file_name() == Some(*stem))
        .ok_or_else(|| "input has no usable filename stem".into())
}

struct Source {
    width: u32,
    height: u32,
    color: image::ColorType,
    pixels: Vec<u8>,
}

impl Source {
    fn read(path: &Path) -> Result<Self> {
        let image = image::ImageReader::with_format(
            std::io::BufReader::new(File::open(path)?),
            ImageFormat::Png,
        )
        .decode()?;
        let (width, height, color) = (image.width(), image.height(), image.color());
        let mut pixels = image.into_bytes();
        swap_sample_endianness(color, &mut pixels);
        Ok(Self {
            width,
            height,
            color,
            pixels,
        })
    }

    fn bit_depth(&self) -> u8 {
        (self.color.bytes_per_pixel() / self.color.channel_count()) * 8
    }

    fn encode(
        &self,
        options: &EncodeOptions,
        accelerator: &mut impl J2kEncodeStageAccelerator,
    ) -> j2k_native::EncodeResult<Vec<u8>> {
        j2k_native::encode_with_accelerator(
            &self.pixels,
            self.width,
            self.height,
            u16::from(self.color.channel_count()),
            self.bit_depth(),
            false,
            options,
            accelerator,
        )
    }

    fn psnr_db(&self, decoded: &[u8]) -> f64 {
        let depth = self.bit_depth();
        let squared_error = if depth == 8 {
            self.pixels
                .iter()
                .zip(decoded)
                .map(|(&input, &output)| (f64::from(input) - f64::from(output)).powi(2))
                .sum::<f64>()
        } else {
            self.pixels
                .as_chunks::<2>()
                .0
                .iter()
                .zip(decoded.as_chunks::<2>().0)
                .map(|(&input, &output)| {
                    (f64::from(u16::from_le_bytes(input)) - f64::from(u16::from_le_bytes(output)))
                        .powi(2)
                })
                .sum::<f64>()
        };
        let samples =
            f64::from(self.width) * f64::from(self.height) * f64::from(self.color.channel_count());
        let mean_squared_error = squared_error / samples;
        let peak = f64::from((1_u32 << depth) - 1);
        10.0 * (peak * peak / mean_squared_error).log10()
    }

    fn channel_names(&self, mct: bool) -> &[&'static str] {
        match (self.color.channel_count(), mct) {
            (1, _) => &["Gray"],
            (2, _) => &["Gray", "Alpha"],
            (3, true) => &["Y", "Cb", "Cr"],
            (4, true) => &["Y", "Cb", "Cr", "Alpha"],
            (3, false) => &["R", "G", "B"],
            _ => &["R", "G", "B", "Alpha"],
        }
    }
}

fn swap_sample_endianness(color: image::ColorType, pixels: &mut [u8]) {
    // The image crate uses native-endian pixels; the codec uses little-endian.
    if cfg!(target_endian = "big") && color.bytes_per_pixel() == color.channel_count() * 2 {
        for sample in pixels.as_chunks_mut::<2>().0 {
            sample.swap(0, 1);
        }
    }
}

fn time_runs<T>(runs: NonZeroUsize, mut run: impl FnMut() -> Result<T>) -> Result<(T, f64)> {
    if runs.get() > 1 {
        run()?;
    }
    let start = Instant::now();
    let output = run()?;
    let mut times = vec![start.elapsed()];
    for _ in 1..runs.get() {
        let start = Instant::now();
        let _output = run()?;
        times.push(start.elapsed());
    }
    times.sort_unstable();
    let low = times[(times.len() - 1) / 2].as_secs_f64();
    let high = times[times.len() / 2].as_secs_f64();
    Ok((output, low.midpoint(high) * 1_000.0))
}

fn export(source: &Source, dir: &Path, mode: Mode, args: &Args) -> Result<()> {
    let components = source.color.channel_count();
    let reversible = !matches!(mode, Mode::Irreversible);
    let deadzone = matches!(mode, Mode::ReversibleDeadzone);
    let quantized = !matches!(mode, Mode::Reversible);
    let use_mct = args.use_mct && components >= 3;
    let defaults = EncodeOptions::default();
    let options = EncodeOptions {
        reversible,
        reversible_deadzone_quantization: deadzone,
        irreversible_quantization_scale: args
            .scale
            .filter(|_| quantized)
            .unwrap_or(defaults.irreversible_quantization_scale),
        num_decomposition_levels: args.levels,
        use_mct,
        use_ht_block_coding: false,
        tile_size: None,
        ..defaults
    };
    let (_, encode_ms) = time_runs(args.timing_runs, || {
        Ok(source.encode(&options, &mut CpuOnlyJ2kEncodeStageAccelerator)?)
    })?;
    let mut pyramid = Pyramid::new(source.width, source.height, args.levels, components);
    let encoded = source.encode(&options, &mut pyramid)?;
    let settings = DecodeSettings::strict();
    let (mut decoded, decode_ms) = time_runs(args.timing_runs, || {
        Ok(Image::new(&encoded, &settings)?.decode_native()?)
    })?;
    if decoded.width != source.width
        || decoded.height != source.height
        || decoded.bit_depth != source.bit_depth()
        || decoded.num_components != u16::from(components)
        || decoded.data.len() != source.pixels.len()
    {
        return Err("decoded image layout differs from the input".into());
    }
    let exact = decoded.data == source.pixels;
    let scale = options.irreversible_quantization_scale;
    let expect_exact = !quantized || (deadzone && scale.to_bits() == 1.0_f32.to_bits());
    if expect_exact && !exact {
        return Err("reversible round-trip did not reproduce the input samples".into());
    }
    let psnr_db = (!exact).then(|| source.psnr_db(&decoded.data));

    pyramid.write(
        &dir.join("debug"),
        mode,
        source.bit_depth(),
        source.channel_names(use_mct),
    )?;
    fs::write(dir.join("encoded.j2c"), &encoded)?;
    swap_sample_endianness(source.color, &mut decoded.data);
    let mut png_file = BufWriter::new(File::create(dir.join("decoded.png"))?);
    png::PngEncoder::new(&mut png_file).write_image(
        &decoded.data,
        source.width,
        source.height,
        source.color.into(),
    )?;
    png_file.flush()?;

    let image_area = f64::from(source.width) * f64::from(source.height);
    let bytes = u32::try_from(encoded.len())?;
    let bpp = 8.0 * f64::from(bytes) / image_area;
    write_json(
        &dir.join("summary.json"),
        &json!({
            "width": source.width,
            "height": source.height,
            "bit_depth": source.bit_depth(),
            "components": components,
            "transform": mode.transform(),
            "quantization": if quantized { "deadzone" } else { "none" },
            "quantization_scale": quantized.then_some(scale),
            "color_transform": if !use_mct { "none" } else if reversible { "RCT" } else { "ICT" },
            "levels": pyramid.levels,
            "encoded_bytes": bytes,
            "bits_per_pixel": bpp,
            "encode_ms": encode_ms,
            "decode_ms": decode_ms,
            "timing_runs": args.timing_runs.get(),
            "round_trip_exact": exact,
            "psnr_db": psnr_db
        }),
    )?;
    println!(
        "{}: {} levels, {bytes} bytes, {bpp:.3} bits/pixel, encode {encode_ms:.2} ms, decode {decode_ms:.2} ms",
        dir.display(),
        pyramid.levels
    );
    Ok(())
}

fn run(args: &Args) -> Result<ExitCode> {
    fs::create_dir_all(&args.out)?;
    let out = args.out.canonicalize()?;
    let mut destinations = HashSet::new();
    let mut status = ExitCode::SUCCESS;
    for input in &args.inputs {
        let jobs = match input_jobs(input, &out) {
            Ok(jobs) => jobs,
            Err(error) => {
                eprintln!("{}: {error}", input.display());
                status = ExitCode::FAILURE;
                continue;
            }
        };
        for (path, dir) in jobs {
            if !destinations.insert(dir.clone()) {
                eprintln!(
                    "{}: output path {} already used",
                    path.display(),
                    dir.display()
                );
                status = ExitCode::FAILURE;
                continue;
            }
            let source = match Source::read(&path) {
                Ok(source) => source,
                Err(error) => {
                    eprintln!("{}: {error}", path.display());
                    status = ExitCode::FAILURE;
                    continue;
                }
            };
            for &mode in args.modes {
                if let Err(error) = export(&source, &dir.join(mode.name()), mode, args) {
                    eprintln!("{} (mode {}): {error}", path.display(), mode.name());
                    status = ExitCode::FAILURE;
                }
            }
        }
    }
    Ok(status)
}

fn main() -> ExitCode {
    match Args::parse().and_then(|args| {
        if let Some(args) = args {
            run(&args)
        } else {
            print!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
    }) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
