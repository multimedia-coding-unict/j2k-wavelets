// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

use image::{imageops, GrayImage, Luma};
use j2k_native::{
    quantize_subband_reference, J2kEncodeStageAccelerator, J2kEncodeStageError,
    J2kEncodeStageResult, J2kQuantizeSubbandJob,
};
use j2k_types::encode_geometry::encode_dwt_level_dimensions;
use serde::Serialize;
use serde_json::json;

use super::{Mode, Result};

const PANEL_PADDING: u32 = 8;

#[derive(Serialize)]
struct Band {
    kind: &'static str,
    resolution: usize,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Band {
    fn area(&self) -> usize {
        self.width as usize * self.height as usize
    }
}

#[derive(Serialize)]
struct BandReport<'a> {
    #[serde(flatten)]
    band: &'a Band,
    min: f32,
    max: f32,
    max_abs: f32,
}

#[derive(Serialize)]
struct QuantizedBandReport<'a> {
    #[serde(flatten)]
    band: &'a Band,
    min: i32,
    max: i32,
    max_abs: u32,
    step: f32,
}

struct CapturedBand {
    unquantized: Vec<f32>,
    quantized: Vec<i32>,
    step: f32,
}

struct ComponentMaps<'a> {
    unquantized: GrayImage,
    quantized: GrayImage,
    diff: GrayImage,
    unquantized_samples: Vec<f32>,
    quantized_samples: Vec<i32>,
    unquantized_bands: Vec<BandReport<'a>>,
    quantized_bands: Vec<QuantizedBandReport<'a>>,
}

pub(super) struct Pyramid {
    width: u32,
    height: u32,
    pub(super) levels: usize,
    components: u8,
    bands: Vec<Band>,
    coefficients: Vec<CapturedBand>,
}

impl Pyramid {
    pub(super) fn new(width: u32, height: u32, requested_levels: u8, components: u8) -> Self {
        let splits =
            encode_dwt_level_dimensions(width, height, requested_levels).collect::<Vec<_>>();
        let (ll_width, ll_height) = splits
            .last()
            .map_or((width, height), |split| (split.low_width, split.low_height));
        let bands = std::iter::once(Band {
            kind: "LL",
            resolution: 0,
            x: 0,
            y: 0,
            width: ll_width,
            height: ll_height,
        })
        .chain(splits.iter().rev().enumerate().flat_map(|(index, split)| {
            [
                ("HL", split.low_width, 0, split.high_width, split.low_height),
                (
                    "LH",
                    0,
                    split.low_height,
                    split.low_width,
                    split.high_height,
                ),
                (
                    "HH",
                    split.low_width,
                    split.low_height,
                    split.high_width,
                    split.high_height,
                ),
            ]
            .map(|(kind, x, y, width, height)| Band {
                kind,
                resolution: index + 1,
                x,
                y,
                width,
                height,
            })
        }))
        .collect();
        Self {
            width,
            height,
            levels: splits.len(),
            components,
            bands,
            coefficients: Vec::new(),
        }
    }

    pub(super) fn require_uniform_step(&self, target: f32) -> Result<()> {
        if self
            .coefficients
            .iter()
            .any(|band| band.step.to_bits() != target.to_bits())
        {
            return Err("the requested wavelet-only step is not exact in every subband".into());
        }
        Ok(())
    }

    pub(super) fn write(
        &self,
        dir: &Path,
        mode: Mode,
        bit_depth: u8,
        channels: &[&str],
        midpoint: bool,
    ) -> Result<()> {
        if self.coefficients.len() != self.bands.len() * usize::from(self.components)
            || channels.len() != usize::from(self.components)
        {
            return Err("encoder did not export a complete wavelet pyramid".into());
        }
        let unquantized_dir = dir.join("unquantized");
        let quantized_dir = dir.join("quantized");
        fs::create_dir_all(&unquantized_dir)?;
        fs::create_dir_all(&quantized_dir)?;

        let components = u32::from(self.components);
        let montage_width = self
            .width
            .checked_mul(components)
            .and_then(|width| width.checked_add(PANEL_PADDING * (components + 1)))
            .ok_or("component montage is too wide")?;
        let montage_height = self
            .height
            .checked_add(2 * PANEL_PADDING)
            .ok_or("component montage is too tall")?;
        let mut unquantized_montage = GrayImage::new(montage_width, montage_height);
        let mut quantized_montage = GrayImage::new(montage_width, montage_height);
        let mut diff = GrayImage::new(montage_width, montage_height);

        let mut unquantized_reports = Vec::new();
        let mut quantized_reports = Vec::new();
        for (index, (bands, channel)) in self
            .coefficients
            .chunks_exact(self.bands.len())
            .zip(channels)
            .enumerate()
        {
            let x = PANEL_PADDING + u32::try_from(index)? * (self.width + PANEL_PADDING);
            let maps = self.pack_component(bands, midpoint)?;
            for (montage, panel) in [
                (&mut unquantized_montage, &maps.unquantized),
                (&mut quantized_montage, &maps.quantized),
                (&mut diff, &maps.diff),
            ] {
                imageops::replace(montage, panel, i64::from(x), i64::from(PANEL_PADDING));
            }
            let map_file = format!("component-{index}.png");
            let float_file = format!("component-{index}.f32le");
            let int_file = format!("component-{index}.i32le");
            maps.unquantized.save(unquantized_dir.join(&map_file))?;
            maps.quantized.save(quantized_dir.join(&map_file))?;
            write_plane(
                &unquantized_dir.join(&float_file),
                maps.unquantized_samples.into_iter().map(f32::to_le_bytes),
            )?;
            write_plane(
                &quantized_dir.join(&int_file),
                maps.quantized_samples.into_iter().map(i32::to_le_bytes),
            )?;
            unquantized_reports.push(json!({
                "index": index,
                "channel": channel,
                "map": map_file,
                "coefficients": float_file,
                "bands": maps.unquantized_bands
            }));
            quantized_reports.push(json!({
                "index": index,
                "channel": channel,
                "map": map_file,
                "coefficients": int_file,
                "bands": maps.quantized_bands
            }));
        }
        unquantized_montage.save(unquantized_dir.join("components.png"))?;
        quantized_montage.save(quantized_dir.join("components.png"))?;
        diff.save(dir.join("diff.png"))?;
        for (dir, stage, format, reports) in [
            (
                unquantized_dir,
                "before_quantization",
                "f32_le",
                unquantized_reports,
            ),
            (
                quantized_dir,
                "after_quantization",
                "i32_le",
                quantized_reports,
            ),
        ] {
            write_json(
                &dir.join("pyramid.json"),
                &json!({
                    "width": self.width,
                    "height": self.height,
                    "bit_depth": bit_depth,
                    "transform": mode.transform(),
                    "levels": self.levels,
                    "stage": stage,
                    "layout": "packed_quadrants_row_major",
                    "coefficient_format": format,
                    "components": reports
                }),
            )?;
        }
        Ok(())
    }

    fn pack_component(
        &self,
        coefficients: &[CapturedBand],
        midpoint: bool,
    ) -> Result<ComponentMaps<'_>> {
        let stride = self.width as usize;
        let count = stride * self.height as usize;
        let mut maps = ComponentMaps {
            unquantized: GrayImage::new(self.width, self.height),
            quantized: GrayImage::new(self.width, self.height),
            diff: GrayImage::new(self.width, self.height),
            unquantized_samples: Vec::new(),
            quantized_samples: Vec::new(),
            unquantized_bands: Vec::new(),
            quantized_bands: Vec::new(),
        };
        maps.unquantized_samples.try_reserve_exact(count)?;
        maps.quantized_samples.try_reserve_exact(count)?;
        maps.unquantized_samples.resize(count, 0.0);
        maps.quantized_samples.resize(count, 0);
        for (band, samples) in self.bands.iter().zip(coefficients) {
            let (min, max) = samples
                .unquantized
                .iter()
                .copied()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), value| {
                    (min.min(value), max.max(value))
                });
            let max_abs = min.abs().max(max.abs());
            let scale = display_magnitude(max_abs, band.resolution);
            let mut quantized_min = i32::MAX;
            let mut quantized_max = i32::MIN;
            let unquantized_rows = samples.unquantized.chunks_exact(band.width as usize);
            let quantized_rows = samples.quantized.chunks_exact(band.width as usize);
            for (y, (unquantized, quantized)) in
                (band.y..).zip(unquantized_rows.zip(quantized_rows))
            {
                let offset = y as usize * stride + band.x as usize;
                maps.unquantized_samples[offset..offset + unquantized.len()]
                    .copy_from_slice(unquantized);
                maps.quantized_samples[offset..offset + quantized.len()].copy_from_slice(quantized);
                for (x, (&value, &bin)) in (band.x..).zip(unquantized.iter().zip(quantized)) {
                    quantized_min = quantized_min.min(bin);
                    quantized_max = quantized_max.max(bin);
                    let reconstructed = reconstruct(bin, samples.step, midpoint);
                    maps.unquantized
                        .put_pixel(x, y, shade(value, scale, band.resolution));
                    maps.quantized
                        .put_pixel(x, y, shade(reconstructed, scale, band.resolution));
                    let error = value - reconstructed;
                    maps.diff.put_pixel(
                        x,
                        y,
                        Luma([gray(255.0 * intensity(error, scale, band.resolution))]),
                    );
                }
            }
            maps.unquantized_bands.push(BandReport {
                band,
                min,
                max,
                max_abs,
            });
            maps.quantized_bands.push(QuantizedBandReport {
                band,
                min: quantized_min,
                max: quantized_max,
                max_abs: quantized_min
                    .unsigned_abs()
                    .max(quantized_max.unsigned_abs()),
                step: samples.step,
            });
        }
        Ok(maps)
    }
}

impl J2kEncodeStageAccelerator for Pyramid {
    fn encode_quantize_subband(
        &mut self,
        job: J2kQuantizeSubbandJob<'_>,
    ) -> J2kEncodeStageResult<Option<Vec<i32>>> {
        // The classic single-tile encoder visits one component at a time:
        // LL, then HL/LH/HH for each resolution, from coarsest to finest.
        let index = self.coefficients.len();
        let band = &self.bands[index % self.bands.len()];
        if index / self.bands.len() >= usize::from(self.components)
            || job.coefficients.len() != band.area()
            || job.coefficients.iter().any(|value| !value.is_finite())
        {
            return Err(J2kEncodeStageError::internal_invariant(
                "unexpected subband at wavelet capture",
            ));
        }
        let allocation_error = |_| {
            J2kEncodeStageError::host_allocation_failed(
                "wavelet capture",
                std::mem::size_of_val(job.coefficients),
            )
        };
        let mut unquantized = Vec::new();
        unquantized
            .try_reserve_exact(band.area())
            .map_err(allocation_error)?;
        unquantized.extend_from_slice(job.coefficients);
        let mut quantized = Vec::new();
        quantized
            .try_reserve_exact(band.area())
            .map_err(allocation_error)?;
        let encoded = quantize_subband_reference(
            job.coefficients,
            job.step_exponent,
            job.step_mantissa,
            job.range_bits,
            job.reversible,
        );
        quantized.extend_from_slice(&encoded);
        let step = if job.reversible {
            1.0
        } else {
            2.0_f32.powi(i32::from(job.range_bits) - i32::from(job.step_exponent))
                * (1.0 + f32::from(job.step_mantissa) / 2048.0)
        };
        self.coefficients.push(CapturedBand {
            unquantized,
            quantized,
            step,
        });
        Ok(Some(encoded))
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "reconstructed coefficients use the unquantized f32 domain"
)]
fn reconstruct(bin: i32, step: f32, midpoint: bool) -> f32 {
    let value = bin as f32;
    let offset = if midpoint {
        0.5 * (bin.signum() as f32)
    } else {
        0.0
    };
    (value + offset) * step
}

fn display_magnitude(value: f32, resolution: usize) -> f32 {
    if resolution == 0 {
        value.abs()
    } else {
        value.abs().ln_1p()
    }
}

fn intensity(value: f32, scale: f32, resolution: usize) -> f32 {
    if scale == 0.0 {
        return f32::from(u8::from(value != 0.0));
    }
    (display_magnitude(value, resolution) / scale).min(1.0)
}

fn shade(value: f32, scale: f32, resolution: usize) -> Luma<u8> {
    let span = if value < 0.0 { -128.0 } else { 127.0 };
    Luma([gray(128.0 + span * intensity(value, scale, resolution))])
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "rounded grayscale values are interpolated between u8 endpoints"
)]
fn gray(value: f32) -> u8 {
    value.round() as u8
}

fn write_plane(path: &Path, samples: impl Iterator<Item = [u8; 4]>) -> Result<()> {
    let mut output = BufWriter::new(File::create(path)?);
    for sample in samples {
        output.write_all(&sample)?;
    }
    output.flush()?;
    Ok(())
}

pub(super) fn write_json(path: &Path, value: &serde_json::Value) -> Result<()> {
    let mut output = BufWriter::new(File::create(path)?);
    serde_json::to_writer_pretty(&mut output, value)?;
    output.write_all(b"\n")?;
    output.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use j2k_native::{
        DecodeSettings, DecoderContext, EncodeOptions, Image, WaveletBandKind, WaveletSamples,
        WaveletSelection,
    };

    #[test]
    fn odd_sized_pyramid_matches_reversible_codestream_coefficients() {
        let (width, height) = (13, 7);
        let pixels = (0..width * height)
            .map(|i| u8::try_from((i * 13 + i * i) % 256).unwrap())
            .collect::<Vec<_>>();
        let mut pyramid = Pyramid::new(width, height, 2, 1);
        let options = EncodeOptions {
            num_decomposition_levels: 2,
            ..EncodeOptions::default()
        };
        let encoded = j2k_native::encode_with_accelerator(
            &pixels,
            width,
            height,
            1,
            8,
            false,
            &options,
            &mut pyramid,
        )
        .unwrap();
        let image = Image::new(&encoded, &DecodeSettings::strict()).unwrap();
        let decoded = image
            .decode_wavelets_with_context(
                &mut DecoderContext::default(),
                &WaveletSelection::default(),
            )
            .unwrap();
        let decoded_bands = &decoded.tiles[0].components[0].bands;
        assert_eq!(decoded_bands.len(), 7);
        assert_eq!(pyramid.coefficients.len(), decoded_bands.len());
        let maps = pyramid
            .pack_component(&pyramid.coefficients, false)
            .unwrap();
        assert_eq!(maps.unquantized, maps.quantized);
        assert!(maps.diff.as_raw().iter().all(|&pixel| pixel == 0));
        for (report, decoded) in maps.unquantized_bands.iter().zip(decoded_bands) {
            let band = report.band;
            let kind = match decoded.kind {
                WaveletBandKind::LowLow => "LL",
                WaveletBandKind::HighLow => "HL",
                WaveletBandKind::LowHigh => "LH",
                WaveletBandKind::HighHigh => "HH",
            };
            assert_eq!(band.kind, kind);
            assert_eq!(band.resolution, usize::from(decoded.resolution));
            assert_eq!(band.width, decoded.rect.width());
            assert_eq!(band.height, decoded.rect.height());
            let WaveletSamples::I64(values) = &decoded.samples else {
                panic!("expected exact reversible coefficients");
            };
            for (row, values) in (0..band.height).zip(values.chunks_exact(band.width as usize)) {
                let start = ((band.y + row) * width + band.x) as usize;
                for (column, &expected) in values.iter().enumerate() {
                    assert_eq!(
                        maps.unquantized_samples[start + column].to_bits(),
                        f32::from(i16::try_from(expected).unwrap()).to_bits()
                    );
                    assert_eq!(i64::from(maps.quantized_samples[start + column]), expected);
                }
            }
        }
    }
}
