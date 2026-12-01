// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

use image::{Rgb, RgbImage};
use j2k_native::{
    J2kEncodeStageAccelerator, J2kEncodeStageError, J2kEncodeStageResult, J2kQuantizeSubbandJob,
};
use j2k_types::encode_geometry::encode_dwt_level_dimensions;
use serde::Serialize;
use serde_json::json;

use super::Result;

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

pub(super) struct Pyramid {
    width: u32,
    height: u32,
    pub(super) levels: usize,
    components: u8,
    bands: Vec<Band>,
    coefficients: Vec<Vec<f32>>,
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

    pub(super) fn write(
        &self,
        dir: &Path,
        transform: &str,
        bit_depth: u8,
        channels: &[&str],
    ) -> Result<()> {
        if self.coefficients.len() != self.bands.len() * usize::from(self.components)
            || channels.len() != usize::from(self.components)
        {
            return Err("encoder did not export a complete wavelet pyramid".into());
        }
        fs::create_dir_all(dir)?;

        let mut reports = Vec::new();
        for (index, (bands, channel)) in self
            .coefficients
            .chunks_exact(self.bands.len())
            .zip(channels)
            .enumerate()
        {
            let (preview, packed, band_reports) = self.pack_component(bands)?;
            let map_file = format!("component-{index}.png");
            let raw_file = format!("component-{index}.f32le");
            preview.save(dir.join(&map_file))?;
            let mut raw = BufWriter::new(File::create(dir.join(&raw_file))?);
            for value in packed {
                raw.write_all(&value.to_le_bytes())?;
            }
            raw.flush()?;
            reports.push(json!({
                "index": index,
                "channel": channel,
                "map": map_file,
                "coefficients": raw_file,
                "bands": band_reports
            }));
        }
        write_json(
            &dir.join("pyramid.json"),
            &json!({
                "width": self.width,
                "height": self.height,
                "bit_depth": bit_depth,
                "transform": transform,
                "levels": self.levels,
                "stage": "before_quantization",
                "layout": "packed_quadrants_row_major",
                "coefficient_format": "f32_le",
                "components": reports
            }),
        )
    }

    fn pack_component(
        &self,
        coefficients: &[Vec<f32>],
    ) -> Result<(RgbImage, Vec<f32>, Vec<BandReport<'_>>)> {
        let mut preview = RgbImage::new(self.width, self.height);
        let stride = self.width as usize;
        let count = stride * self.height as usize;
        let mut packed = Vec::new();
        packed.try_reserve_exact(count)?;
        packed.resize(count, 0.0);
        let mut reports = Vec::new();
        for (band, samples) in self.bands.iter().zip(coefficients) {
            let (min, max) = samples
                .iter()
                .copied()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), value| {
                    (min.min(value), max.max(value))
                });
            let max_abs = min.abs().max(max.abs());
            let scale = if band.resolution == 0 {
                max_abs
            } else {
                max_abs.ln_1p()
            };
            for (row, values) in (0..band.height).zip(samples.chunks_exact(band.width as usize)) {
                let offset = (band.y + row) as usize * stride + band.x as usize;
                packed[offset..offset + values.len()].copy_from_slice(values);
                for (column, &value) in (band.x..).zip(values) {
                    preview.put_pixel(column, band.y + row, color(value, scale, band.resolution));
                }
            }
            reports.push(BandReport {
                band,
                min,
                max,
                max_abs,
            });
        }
        Ok((preview, packed, reports))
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
        let mut values = Vec::new();
        values.try_reserve_exact(band.area()).map_err(|_| {
            J2kEncodeStageError::host_allocation_failed(
                "wavelet capture",
                std::mem::size_of_val(job.coefficients),
            )
        })?;
        values.extend_from_slice(job.coefficients);
        self.coefficients.push(values);
        // Observe the coefficients and let native code perform quantization.
        Ok(None)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "rounded colors are interpolated between u8 endpoints"
)]
fn color(value: f32, scale: f32, resolution: usize) -> Rgb<u8> {
    if scale == 0.0 {
        return Rgb([128; 3]);
    }
    let (endpoint, intensity): ([u8; 3], f32) = if resolution == 0 {
        let gray = if value < 0.0 { 0 } else { 255 };
        ([gray; 3], value.abs() / scale)
    } else {
        let hue = if value < 0.0 {
            [238, 132, 32]
        } else {
            [37, 112, 218]
        };
        (hue, value.abs().ln_1p() / scale)
    };
    Rgb(endpoint.map(|channel| (128.0 + (f32::from(channel) - 128.0) * intensity).round() as u8))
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
        let (_, packed, reports) = pyramid.pack_component(&pyramid.coefficients).unwrap();
        for (report, decoded) in reports.iter().zip(decoded_bands) {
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
                for (&actual, &expected) in packed[start..start + values.len()].iter().zip(values) {
                    assert_eq!(
                        actual.to_bits(),
                        f32::from(i16::try_from(expected).unwrap()).to_bits()
                    );
                }
            }
        }
    }
}
