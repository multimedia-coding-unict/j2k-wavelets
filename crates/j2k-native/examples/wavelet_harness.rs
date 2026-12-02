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
use j2k_codec_math::mct::{
    ICT_FWD_CB_B, ICT_FWD_CB_G, ICT_FWD_CB_R, ICT_FWD_CR_B, ICT_FWD_CR_G, ICT_FWD_CR_R,
    ICT_FWD_Y_B, ICT_FWD_Y_G, ICT_FWD_Y_R, ICT_INV_B_CB, ICT_INV_G_CB, ICT_INV_G_CR, ICT_INV_R_CR,
};
use j2k_native::{
    CpuOnlyJ2kEncodeStageAccelerator, DecodeSettings, EncodeOptions, Image,
    J2kEncodeStageAccelerator,
};
use serde_json::json;

#[path = "wavelet_harness/controlled.rs"]
mod controlled;
#[path = "wavelet_harness/pyramid.rs"]
mod pyramid;
use controlled::Reconstruction;
use pyramid::{write_json, Pyramid};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const USAGE: &str = "\
Usage: harness/run_harness.sh [--out DIR] [--mode 53|53d|97|sweep | --sweep]
                              [--scale S] [--levels N] [--no-mct | --wavelet-only]
                              [--subband-weighted] [--midpoint] [--summary-only]
                              [--timing-runs N] INPUT...

Encode PNG files as classic JPEG 2000 and export wavelet pyramids before and
after quantization, plus a difference map. Directories are searched for PNGs.
Mode 53d uses the 5/3 transform with deadzone quantization. --scale sets the
quantization scale for 53d or 97 (default: 1).
--wavelet-only requires 53d or 97, applies the irreversible color transform
(ICT) to the first three channels before encoding, and uses --scale as an
exact whole-number step in all bands, with bin-edge reconstruction.
--subband-weighted uses --scale divided by each band's synthesis norm.
--midpoint reconstructs nonzero bins at their midpoint (integer for 53d).
Both options require --wavelet-only and can be selected independently.
--summary-only writes summary.json without the codestream, PNGs, or maps.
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
    wavelet_only: Option<ControlledOptions>,
    summary_only: bool,
    timing_runs: NonZeroUsize,
    inputs: Vec<PathBuf>,
}

#[derive(Clone, Copy, Default)]
struct ControlledOptions {
    subband_weighted: bool,
    midpoint: bool,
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
            wavelet_only: None,
            summary_only: false,
            timing_runs: NonZeroUsize::MIN,
            inputs: Vec::new(),
        };
        let mut wavelet_only = false;
        let mut controlled = ControlledOptions::default();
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
                Some("--wavelet-only") => wavelet_only = true,
                Some("--subband-weighted") => controlled.subband_weighted = true,
                Some("--midpoint") => controlled.midpoint = true,
                Some("--summary-only") => args.summary_only = true,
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
        if wavelet_only {
            if !matches!(args.modes, [Mode::ReversibleDeadzone | Mode::Irreversible]) {
                return Err("--wavelet-only requires --mode 53d or --mode 97".into());
            }
            args.wavelet_only = Some(controlled);
        } else if controlled.subband_weighted || controlled.midpoint {
            return Err("--subband-weighted and --midpoint require --wavelet-only".into());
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

    /// Encode, applying the harness ICT to the input samples when `ict` is
    /// set. The forward transform runs on every call so timed runs include
    /// it. Luma and chroma leave the sample range, so the biased components
    /// take one extra bit of depth.
    fn encode_input(
        &self,
        scratch: &mut Vec<u8>,
        ict: bool,
        options: &EncodeOptions,
        accelerator: &mut impl J2kEncodeStageAccelerator,
    ) -> j2k_native::EncodeResult<Vec<u8>> {
        if ict {
            self.apply_ict(scratch);
        }
        j2k_native::encode_with_accelerator(
            if ict {
                scratch.as_slice()
            } else {
                &self.pixels
            },
            self.width,
            self.height,
            u16::from(self.color.channel_count()),
            self.bit_depth() + u8::from(ict),
            false,
            options,
            accelerator,
        )
    }

    /// Decode with the native decoder. Only the untransformed modes use
    /// this; the wavelet-only setup decodes through `controlled` instead.
    fn decode(&self, encoded: &[u8]) -> Result<Vec<u8>> {
        let decoded = Image::new(encoded, &DecodeSettings::strict())?.decode_native()?;
        if decoded.width != self.width
            || decoded.height != self.height
            || decoded.bit_depth != self.bit_depth()
            || decoded.num_components != u16::from(self.color.channel_count())
            || decoded.data.len() != self.pixels.len()
        {
            return Err("decoded image layout differs from the input".into());
        }
        Ok(decoded.data)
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

    /// Forward irreversible color transform of the first three channels,
    /// the JPEG 2000 ICT (T.800 G.3), on the centered samples the codec's
    /// own forward path uses:
    ///
    /// ```text
    /// Y  =  0.299   R + 0.587   G + 0.114   B
    /// Cb = -0.16875 R - 0.33126 G + 0.5     B
    /// Cr =  0.5     R - 0.41869 G - 0.08131 B
    /// ```
    ///
    /// The codec pairs its own ICT with the irreversible 9/7 wavelet only,
    /// so the wavelet-only setup applies it here instead and encodes plain
    /// unsigned components. Each centered result is rounded into an
    /// unsigned sample biased by `2^depth` at `depth + 1` bits; the
    /// encoder's unsigned level shift of `2^depth` removes the bias again,
    /// so the coded coefficients are the centered luma and chroma. The
    /// fused multiply-adds use the codec's `mct` constants in its own
    /// order, and the transform runs on little-endian samples in place,
    /// into `scratch`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "samples below 2^17 keep full f32 precision, and biased ICT samples fit one extra bit of depth, within u32"
    )]
    fn apply_ict(&self, scratch: &mut Vec<u8>) {
        let depth = self.bit_depth();
        let sample_bytes = usize::from(depth.div_ceil(8));
        let out_sample_bytes = usize::from((depth + 1).div_ceil(8));
        let components = usize::from(self.color.channel_count());
        let bias = 2.0_f32.powi(i32::from(depth));
        let level_shift = bias / 2.0;
        scratch.clear();
        for pixel in self.pixels.chunks_exact(components * sample_bytes) {
            let sample = |channel: usize| {
                read_le_sample(&pixel[channel * sample_bytes..(channel + 1) * sample_bytes])
            };
            let centered = |channel: usize| sample(channel) as f32 - level_shift;
            let (r, g, b) = (centered(0), centered(1), centered(2));
            let y = ICT_FWD_Y_B.mul_add(b, ICT_FWD_Y_R.mul_add(r, ICT_FWD_Y_G * g));
            let cb = ICT_FWD_CB_B.mul_add(b, ICT_FWD_CB_R.mul_add(r, ICT_FWD_CB_G * g));
            let cr = ICT_FWD_CR_B.mul_add(b, ICT_FWD_CR_R.mul_add(r, ICT_FWD_CR_G * g));
            for value in [y, cb, cr] {
                write_le_sample(scratch, (value + bias).round() as u32, out_sample_bytes);
            }
            for channel in 3..components {
                write_le_sample(scratch, sample(channel), out_sample_bytes);
            }
        }
    }

    /// Undo the ICT input biasing and map quantized luma and chroma back to
    /// RGB with the inverse ICT (T.800 G.3):
    ///
    /// ```text
    /// R = Y + 1.402 Cr
    /// G = Y - 0.34413 Cb - 0.71414 Cr
    /// B = Y + 1.772 Cb
    /// ```
    ///
    /// `biased` holds the interleaved decoded components at `depth + 1`
    /// bits. Unbiasing sheds `2^depth` from each transformed channel, and
    /// the recovered centered samples re-add the level shift of
    /// `2^(depth - 1)` before rounding. Quantization and the ICT's own
    /// rounding leave the recovered samples outside their source range, so
    /// they clip to the source depth like a decoder. Unlike the RCT it
    /// replaces, the ICT is irreversible: even a unit quantization step
    /// keeps the recovered samples within about one unit of the input.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "decoded samples below 2^17 keep full f32 precision, and clamped samples fit the source depth, within u32"
    )]
    fn inverse_ict(&self, biased: &[u8]) -> Vec<u8> {
        let depth = self.bit_depth();
        let sample_bytes = usize::from(depth.div_ceil(8));
        let in_sample_bytes = usize::from((depth + 1).div_ceil(8));
        let components = usize::from(self.color.channel_count());
        let bias = 2.0_f32.powi(i32::from(depth));
        let level_shift = bias / 2.0;
        let max_value = (1_i64 << depth) - 1;
        let mut output = Vec::new();
        for pixel in biased.chunks_exact(components * in_sample_bytes) {
            let sample = |channel: usize| {
                i64::from(read_le_sample(
                    &pixel[channel * in_sample_bytes..(channel + 1) * in_sample_bytes],
                ))
            };
            let y = sample(0) as f32 - bias;
            let cb = sample(1) as f32 - bias;
            let cr = sample(2) as f32 - bias;
            // The fused expressions of the codec's inverse ICT.
            let r = ICT_INV_R_CR.mul_add(cr, y);
            let g = ICT_INV_G_CR.mul_add(cr, ICT_INV_G_CB.mul_add(cb, y));
            let b = ICT_INV_B_CB.mul_add(cb, y);
            for value in [r, g, b] {
                let recovered = (value + level_shift).round() as i64;
                write_le_sample(
                    &mut output,
                    recovered.clamp(0, max_value) as u32,
                    sample_bytes,
                );
            }
            for channel in 3..components {
                let value = sample(channel).clamp(0, max_value);
                write_le_sample(&mut output, value as u32, sample_bytes);
            }
        }
        output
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

/// One little-endian sample of at most four bytes.
fn read_le_sample(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .rev()
        .fold(0_u32, |value, &byte| (value << 8) | u32::from(byte))
}

fn write_le_sample(out: &mut Vec<u8>, value: u32, bytes: usize) {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "each shift keeps the low eight bits"
    )]
    fn byte(value: u32, shift: usize) -> u8 {
        (value >> (8 * shift)) as u8
    }
    debug_assert_eq!(value >> (8 * bytes), 0, "sample exceeds its storage");
    for index in 0..bytes {
        out.push(byte(value, index));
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

fn encode_options(
    source: &Source,
    encode_depth: u8,
    args: &Args,
    mode: Mode,
) -> Result<EncodeOptions> {
    let quantized = !matches!(mode, Mode::Reversible);
    let defaults = EncodeOptions::default();
    let scale = args
        .scale
        .filter(|_| quantized)
        .unwrap_or(defaults.irreversible_quantization_scale);
    let mut options = EncodeOptions {
        reversible: !matches!(mode, Mode::Irreversible),
        reversible_deadzone_quantization: matches!(mode, Mode::ReversibleDeadzone),
        irreversible_quantization_scale: scale,
        num_decomposition_levels: args.levels,
        use_mct: args.wavelet_only.is_none() && args.use_mct && source.color.channel_count() >= 3,
        use_ht_block_coding: false,
        tile_size: None,
        ..defaults
    };
    if let Some(control) = args.wavelet_only {
        if scale.fract() != 0.0 || scale > 2.0_f32.powi(i32::from(source.bit_depth())) {
            return Err("--wavelet-only needs a whole-number --scale from 1 to 2^bit_depth".into());
        }
        options.guard_bits = controlled::GUARD_BITS;
        options.write_plt = true;
        let levels = controlled::levels(source, args.levels);
        let components = source.color.channel_count();
        match (mode, control.subband_weighted) {
            (Mode::ReversibleDeadzone, true) => {
                options.irreversible_quantization_profile =
                    Some(controlled::weighted_53_profile(components, levels, scale));
                options.irreversible_quantization_scale = 1.0;
            }
            (Mode::Irreversible, true) => {
                options.irreversible_quantization_scale =
                    controlled::weighted_97_scale(levels, scale);
            }
            (Mode::Irreversible, false) => {
                options.irreversible_quantization_profile = Some(controlled::uniform_97_profile(
                    components,
                    encode_depth,
                    levels,
                    scale,
                )?);
                options.irreversible_quantization_scale = controlled::profile_scale();
            }
            _ => {}
        }
    }
    Ok(options)
}

fn encode_and_time(
    source: &Source,
    ict: bool,
    options: &EncodeOptions,
    pyramid: &mut Pyramid,
    args: &Args,
    scale: f32,
) -> Result<(Vec<u8>, f64)> {
    let mut scratch = Vec::new();
    let mut encoded = source.encode_input(&mut scratch, ict, options, pyramid)?;
    if let Some(control) = args.wavelet_only {
        if !control.subband_weighted {
            pyramid.require_uniform_step(scale)?;
        }
        controlled::remove_redundant_qcc(&mut encoded)?;
    }
    let (_, encode_ms) = time_runs(args.timing_runs, || {
        Ok(source.encode_input(
            &mut scratch,
            ict,
            options,
            &mut CpuOnlyJ2kEncodeStageAccelerator,
        )?)
    })?;
    Ok((encoded, encode_ms))
}

fn export(source: &Source, dir: &Path, mode: Mode, args: &Args) -> Result<()> {
    let components = source.color.channel_count();
    let quantized = !matches!(mode, Mode::Reversible);
    let wavelet_only = args.wavelet_only.is_some();
    // The codec pairs the ICT with the irreversible 9/7 wavelet only, so the
    // wavelet-only setup applies it to the input pixels instead. Images with
    // fewer than three channels keep coding their channels directly.
    let ict = wavelet_only && components >= 3;
    let encode_depth = source.bit_depth() + u8::from(ict);
    let decode_layout = controlled::Layout {
        width: source.width,
        height: source.height,
        components: usize::from(components),
        depth: encode_depth,
    };
    let options = encode_options(source, encode_depth, args, mode)?;
    let scale = args
        .scale
        .unwrap_or(EncodeOptions::default().irreversible_quantization_scale);
    let midpoint = args
        .wavelet_only
        .map_or(!options.reversible, |control| control.midpoint);
    let reconstruction = match (mode, midpoint) {
        (Mode::ReversibleDeadzone, true) => Reconstruction::IntegerMidpoint,
        (Mode::Irreversible, true) => Reconstruction::Midpoint,
        _ => Reconstruction::Edge,
    };
    let mut pyramid = Pyramid::new(source.width, source.height, args.levels, components);
    let (encoded, encode_ms) = encode_and_time(source, ict, &options, &mut pyramid, args, scale)?;
    let (mut decoded, decode_ms) = time_runs(args.timing_runs, || {
        if !wavelet_only {
            return source.decode(&encoded);
        }
        let biased = controlled::decode(&decode_layout, &encoded, reconstruction)?;
        Ok(if ict {
            source.inverse_ict(&biased)
        } else {
            biased
        })
    })?;
    let exact = decoded == source.pixels;
    // The harness-applied ICT is irreversible, so only the plain modes can
    // reproduce the input samples exactly.
    let expect_exact = !ict
        && (!quantized
            || (options.reversible_deadzone_quantization && scale.to_bits() == 1.0_f32.to_bits()));
    if expect_exact && !exact {
        return Err("reversible round-trip did not reproduce the input samples".into());
    }
    let psnr_db = (!exact).then(|| source.psnr_db(&decoded));

    if args.summary_only {
        fs::create_dir_all(dir)?;
    } else {
        let channels = if ict {
            ict_channel_names(usize::from(components))
        } else {
            source.channel_names(options.use_mct)
        };
        pyramid.write(
            &dir.join("debug"),
            mode,
            encode_depth,
            channels,
            reconstruction,
        )?;
        fs::write(dir.join("encoded.j2c"), &encoded)?;
        write_decoded_png(source, dir, &mut decoded)?;
    }

    let image_area = f64::from(source.width) * f64::from(source.height);
    let bytes = u32::try_from(encoded.len())?;
    let bpp = 8.0 * f64::from(bytes) / image_area;
    let color_transform = match (ict, options.use_mct, options.reversible) {
        (true, _, _) | (false, true, false) => "ICT",
        (false, true, true) => "RCT",
        (false, false, _) => "none",
    };
    write_summary(
        source,
        dir,
        &Summary {
            encoded_bit_depth: encode_depth,
            components,
            mode,
            scale: quantized.then_some(scale),
            wavelet_only,
            subband_weighted: args
                .wavelet_only
                .map_or(!options.reversible, |control| control.subband_weighted),
            reconstruction,
            color_transform,
            levels: pyramid.levels,
            bytes,
            bpp,
            encode_ms,
            decode_ms,
            timing_runs: args.timing_runs.get(),
            psnr_db,
        },
    )?;
    println!(
        "{}: {} levels, {bytes} bytes, {bpp:.3} bits/pixel, encode {encode_ms:.2} ms, decode {decode_ms:.2} ms",
        dir.display(),
        pyramid.levels
    );
    Ok(())
}

/// The run measurements `summary.json` records. `psnr_db` is `None` when the
/// round trip reproduced the input samples exactly.
struct Summary {
    encoded_bit_depth: u8,
    components: u8,
    mode: Mode,
    scale: Option<f32>,
    wavelet_only: bool,
    subband_weighted: bool,
    reconstruction: Reconstruction,
    color_transform: &'static str,
    levels: usize,
    bytes: u32,
    bpp: f64,
    encode_ms: f64,
    decode_ms: f64,
    timing_runs: usize,
    psnr_db: Option<f64>,
}

fn write_summary(source: &Source, dir: &Path, summary: &Summary) -> Result<()> {
    let Summary {
        encoded_bit_depth,
        components,
        mode,
        scale,
        wavelet_only,
        subband_weighted,
        reconstruction,
        color_transform,
        levels,
        bytes,
        bpp,
        encode_ms,
        decode_ms,
        timing_runs,
        psnr_db,
    } = summary;
    let quantized = !matches!(mode, Mode::Reversible);
    let quantization_weighting = match (quantized, subband_weighted) {
        (false, _) => "none",
        (true, false) => "uniform",
        (true, true) => "synthesis",
    };
    write_json(
        &dir.join("summary.json"),
        &json!({
            "width": source.width,
            "height": source.height,
            "bit_depth": source.bit_depth(),
            "encoded_bit_depth": encoded_bit_depth,
            "components": components,
            "transform": mode.transform(),
            "quantization": if quantized { "deadzone" } else { "none" },
            "quantization_scale": scale,
            "quantization_weighting": quantization_weighting,
            "wavelet_only": wavelet_only,
            "reconstruction": reconstruction.name(),
            "color_transform": color_transform,
            "levels": levels,
            "encoded_bytes": bytes,
            "bits_per_pixel": bpp,
            "encode_ms": encode_ms,
            "decode_ms": decode_ms,
            "timing_runs": timing_runs,
            "round_trip_exact": psnr_db.is_none(),
            "psnr_db": psnr_db
        }),
    )?;
    Ok(())
}

/// Channel names for the harness-applied ICT.
fn ict_channel_names(components: usize) -> &'static [&'static str] {
    if components >= 4 {
        &["Y", "Cb", "Cr", "Alpha"]
    } else {
        &["Y", "Cb", "Cr"]
    }
}

/// Write the reconstruction as a PNG in the source's sample layout.
fn write_decoded_png(source: &Source, dir: &Path, decoded: &mut [u8]) -> Result<()> {
    swap_sample_endianness(source.color, decoded);
    let mut png_file = BufWriter::new(File::create(dir.join("decoded.png"))?);
    png::PngEncoder::new(&mut png_file).write_image(
        decoded,
        source.width,
        source.height,
        source.color.into(),
    )?;
    png_file.flush()?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn ict_source() -> Source {
        Source {
            width: 13,
            height: 9,
            color: image::ColorType::Rgb8,
            pixels: (0..13 * 9 * 3)
                .map(|i| u8::try_from((i * 13 + i * i) % 256).unwrap())
                .collect(),
        }
    }

    #[test]
    fn ict_input_and_inverse_recover_the_original_samples_closely() {
        // The ICT is irreversible: each forward component is rounded, and
        // the inverse coefficients (largest 1.772) spread that error across
        // the recovered RGB samples. The spread stays below one unit before
        // the inverse's own rounding, so no sample can be off by more than
        // one.
        let source = ict_source();
        let mut biased = Vec::new();
        source.apply_ict(&mut biased);
        let recovered = source.inverse_ict(&biased);
        let worst = source
            .pixels
            .iter()
            .zip(&recovered)
            .map(|(&input, &output)| i64::from(input).abs_diff(i64::from(output)))
            .max()
            .unwrap();
        assert!(worst <= 1, "worst sample error {worst}");
    }

    #[test]
    fn wavelet_only_ict_stays_close_to_the_input_at_a_unit_step() {
        // A unit deadzone step carries every quantized coefficient exactly,
        // so the only error left is the ICT's own rounding, which the
        // inverse keeps within a sample of the input RGB.
        let source = ict_source();
        let args = Args {
            out: PathBuf::new(),
            modes: &[],
            levels: 5,
            scale: Some(1.0),
            use_mct: true,
            wavelet_only: Some(ControlledOptions::default()),
            summary_only: false,
            timing_runs: NonZeroUsize::MIN,
            inputs: Vec::new(),
        };
        let options = encode_options(
            &source,
            source.bit_depth() + 1,
            &args,
            Mode::ReversibleDeadzone,
        )
        .unwrap();
        let mut scratch = Vec::new();
        let encoded = source
            .encode_input(
                &mut scratch,
                true,
                &options,
                &mut CpuOnlyJ2kEncodeStageAccelerator,
            )
            .unwrap();
        let layout = controlled::Layout {
            width: source.width,
            height: source.height,
            components: 3,
            depth: source.bit_depth() + 1,
        };
        let biased =
            controlled::decode(&layout, &encoded, Reconstruction::IntegerMidpoint).unwrap();
        let recovered = source.inverse_ict(&biased);
        let worst = source
            .pixels
            .iter()
            .zip(&recovered)
            .map(|(&input, &output)| i64::from(input).abs_diff(i64::from(output)))
            .max()
            .unwrap();
        assert!(worst <= 1, "worst sample error {worst}");
    }

    #[test]
    fn wavelet_only_matches_steps_and_overrides_97_reconstruction() {
        let source = ict_source();
        let step = 11.0;
        let args = Args {
            out: PathBuf::new(),
            modes: &[],
            levels: 5,
            scale: Some(step),
            use_mct: true,
            wavelet_only: Some(ControlledOptions::default()),
            summary_only: false,
            timing_runs: NonZeroUsize::MIN,
            inputs: Vec::new(),
        };
        let encode_depth = source.bit_depth() + 1;
        let layout = controlled::Layout {
            width: source.width,
            height: source.height,
            components: 3,
            depth: encode_depth,
        };
        let mut headers = Vec::new();
        for mode in [Mode::ReversibleDeadzone, Mode::Irreversible] {
            let options = encode_options(&source, encode_depth, &args, mode).unwrap();
            assert!(!options.use_mct);
            let mut scratch = Vec::new();
            let mut pyramid = Pyramid::new(source.width, source.height, args.levels, 3);
            let mut encoded = source
                .encode_input(&mut scratch, true, &options, &mut pyramid)
                .unwrap();
            assert_eq!(
                source
                    .encode_input(
                        &mut scratch,
                        true,
                        &options,
                        &mut CpuOnlyJ2kEncodeStageAccelerator
                    )
                    .unwrap(),
                encoded
            );
            pyramid.require_uniform_step(step).unwrap();
            let controlled = controlled::decode(&layout, &encoded, Reconstruction::Edge).unwrap();
            let native = Image::new(&encoded, &DecodeSettings::strict())
                .unwrap()
                .decode_native()
                .unwrap()
                .data;
            if options.reversible {
                assert_eq!(controlled, native);
                let midpoint =
                    controlled::decode(&layout, &encoded, Reconstruction::IntegerMidpoint).unwrap();
                assert_ne!(controlled, midpoint);
            } else {
                assert_ne!(controlled, native);
                let midpoint =
                    controlled::decode(&layout, &encoded, Reconstruction::Midpoint).unwrap();
                assert_eq!(midpoint, native);
            }
            controlled::remove_redundant_qcc(&mut encoded).unwrap();
            assert_eq!(
                controlled::decode(&layout, &encoded, Reconstruction::Edge).unwrap(),
                controlled
            );

            let tile_start = encoded
                .windows(2)
                .position(|bytes| bytes == [0xff, 0x90])
                .unwrap();
            let mut header = encoded[..tile_start].to_vec();
            let cod = header
                .windows(2)
                .position(|bytes| bytes == [0xff, 0x52])
                .unwrap();
            assert_eq!(header[cod + 8], 0);
            assert_eq!(header[cod + 13], u8::from(options.reversible));
            header[cod + 13] = 0;
            headers.push(header);
        }
        assert_eq!(headers[0], headers[1]);
    }

    #[test]
    fn weighted_53_profile_changes_the_steps_and_survives_sharing_qcd() {
        let source = ict_source();
        let args = Args {
            out: PathBuf::new(),
            modes: &[],
            levels: 5,
            scale: Some(11.0),
            use_mct: true,
            wavelet_only: Some(ControlledOptions {
                subband_weighted: true,
                midpoint: true,
            }),
            summary_only: false,
            timing_runs: NonZeroUsize::MIN,
            inputs: Vec::new(),
        };
        let depth = source.bit_depth() + 1;
        let options = encode_options(&source, depth, &args, Mode::ReversibleDeadzone).unwrap();
        let layout = controlled::Layout {
            width: source.width,
            height: source.height,
            components: 3,
            depth,
        };
        let mut pyramid = Pyramid::new(source.width, source.height, args.levels, 3);
        let mut encoded = source
            .encode_input(&mut Vec::new(), true, &options, &mut pyramid)
            .unwrap();
        assert!(pyramid.require_uniform_step(11.0).is_err());
        let before =
            controlled::decode(&layout, &encoded, Reconstruction::IntegerMidpoint).unwrap();
        let length = encoded.len();
        controlled::remove_redundant_qcc(&mut encoded).unwrap();
        assert!(encoded.len() < length);
        assert_eq!(
            controlled::decode(&layout, &encoded, Reconstruction::IntegerMidpoint).unwrap(),
            before
        );
    }
}
