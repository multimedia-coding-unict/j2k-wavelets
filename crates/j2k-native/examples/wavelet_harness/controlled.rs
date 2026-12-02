// SPDX-License-Identifier: MIT OR Apache-2.0

use j2k_native::{
    decode_j2k_code_block_scalar_with_workspace,
    decode_j2k_code_block_scalar_with_workspace_midpoint,
    irreversible_quantization_step_for_subband, DecodeSettings, DecoderContext, HtCodeBlockDecoder,
    Image, IrreversibleQuantizationSubbandScales, J2kClassicReconstruction, J2kCodeBlockDecodeJob,
    J2kCodeBlockDecodeWorkspace, J2kSubBandType,
};

use super::{Result, Source};

pub(super) const GUARD_BITS: u8 = 2;

/// The component layout the harness encodes and decodes.
pub(super) struct Layout {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) components: usize,
    pub(super) depth: u8,
}

pub(super) fn levels(source: &Source, requested: u8) -> u8 {
    requested.min(j2k_types::encode_geometry::maximum_decomposition_levels(
        source.width,
        source.height,
    ))
}

pub(super) fn uniform_97_profile(
    components: u8,
    bit_depth: u8,
    levels: u8,
    step: f32,
) -> Result<Vec<Vec<f32>>> {
    let mut weights = vec![band_weight(
        bit_depth,
        levels,
        levels,
        J2kSubBandType::LowLow,
        0,
        step,
    )?];
    for level in (1..=levels).rev() {
        for (band, gain) in [
            (J2kSubBandType::HighLow, 1),
            (J2kSubBandType::LowHigh, 1),
            (J2kSubBandType::HighHigh, 2),
        ] {
            weights.push(band_weight(bit_depth, level, levels, band, gain, step)?);
        }
    }
    Ok(vec![weights; usize::from(components)])
}

pub(super) fn weighted_53_profile(components: u8, levels: u8, scale: f32) -> Vec<Vec<f32>> {
    // Work in the linearized 5/3 synthesis basis, ignoring edge extension
    // and lifting floors. At the finest level, the low impulse is a tent
    // [1, 2, 1]/2 and the high impulse is [-1, -2, 6, -2, -1]/8.
    // Each finer low-pass inverse linearly interpolates between those taps.
    let energies = |level: u8| {
        let spacing = 2.0_f64.powi(i32::from(level) - 1);
        let adjacent = (spacing - 1.0 / spacing) / 3.0;
        let squares = spacing - adjacent;
        (
            1.5 * squares + adjacent,
            0.71875 * squares - 0.3125 * adjacent,
        )
    };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "narrow the rounded step once to the codec's f32 input"
    )]
    let step = |norm: f64| (f64::from(scale) / norm).round().max(1.0) as f32;
    let mut steps = vec![step(if levels == 0 { 1.0 } else { energies(levels).0 })];
    for level in (1..=levels).rev() {
        let (low, high) = energies(level);
        let mixed = step((low * high).sqrt());
        steps.extend([mixed, mixed, step(high)]);
    }
    vec![steps; usize::from(components)]
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "narrow the positive scale once to the codec's f32 input"
)]
pub(super) fn weighted_97_scale(levels: u8, scale: f32) -> f32 {
    // The default 9/7 norms include a factor of two per high-pass axis,
    // canceled in the stored step by that band's log_gain. Cancel the
    // remaining common factors so the actual step is scale / synthesis norm.
    // The encoder normalizes to the first-level LL or HL norm in
    // D97_ENERGY_GAINS (quantize.rs).
    let low_energy = 1.965_907_314_575_295_7_f64;
    let high_energy = 2.080_871_927_589_849_f64;
    let reference = match levels {
        0 => 1.0,
        1 => low_energy,
        _ => (low_energy * high_energy).sqrt(),
    };
    (f64::from(scale) * f64::from(profile_scale()) / reference) as f32
}

pub(super) fn profile_scale() -> f32 {
    // Cancel the baseline factor of 2^-guard_bits before applying the profile.
    f32::from(1_u8 << GUARD_BITS)
}

fn band_weight(
    bit_depth: u8,
    level: u8,
    levels: u8,
    band: J2kSubBandType,
    log_gain: u8,
    target: f32,
) -> Result<f32> {
    // A profile weight at profile_scale() is equivalent to an unguarded global
    // multiplier for one band. Search the ordered positive f32 representations
    // for a multiplier that writes the exact step after QCD/QCC rounding.
    let mut lower = 0;
    let mut upper = f32::INFINITY.to_bits();
    while upper - lower > 1 {
        let middle = u32::midpoint(lower, upper);
        let weight = f32::from_bits(middle);
        let step = irreversible_quantization_step_for_subband(
            bit_depth,
            0,
            weight,
            IrreversibleQuantizationSubbandScales::default(),
            band,
            level,
            levels,
        );
        let delta = 2.0_f32
            .powi(i32::from(bit_depth) + i32::from(log_gain) - i32::from(step.exponent))
            * (1.0 + f32::from(step.mantissa) / 2048.0);
        match delta.total_cmp(&target) {
            std::cmp::Ordering::Less => lower = middle,
            std::cmp::Ordering::Greater => upper = middle,
            std::cmp::Ordering::Equal => return Ok(weight),
        }
    }
    Err("the requested wavelet-only step is not exactly representable in QCD/QCC".into())
}

pub(super) fn remove_redundant_qcc(encoded: &mut Vec<u8>) -> Result<()> {
    // The profile API writes one QCC per component. For this experiment all
    // components share the QCD, so omit the duplicate markers before counting
    // bytes. This leaves the tile-part lengths unchanged.
    let mut offset = 2; // After SOC.
    let mut qcd = 0..0;
    let mut qcc = None::<std::ops::Range<usize>>;
    while let Some(&[0xff, marker, hi, lo]) = encoded.get(offset..offset + 4) {
        if marker == 0x90 {
            if let Some(range) = qcc {
                encoded.drain(range);
            }
            return Ok(());
        }
        let body = offset + 4;
        let end = offset + 2 + usize::from(u16::from_be_bytes([hi, lo]));
        if !(body..=encoded.len()).contains(&end) {
            break;
        }
        if marker == 0x5c {
            qcd = body..end;
        } else if marker == 0x5d {
            // These streams have at most four PNG channels, so Cqcc is one byte.
            if encoded.get(body + 1..end) != Some(&encoded[qcd.clone()])
                || qcc.as_ref().is_some_and(|range| range.end != offset)
            {
                return Err("expected consecutive QCC markers identical to the shared QCD".into());
            }
            qcc = Some(qcc.map_or(offset, |range| range.start)..end);
        }
        offset = end;
    }
    Err("could not find the tile part after the wavelet-only main header".into())
}

#[derive(Clone, Copy)]
pub(super) enum Reconstruction {
    Edge,
    Midpoint,
    IntegerMidpoint,
}

impl Reconstruction {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Edge => "bin_edge",
            Self::Midpoint | Self::IntegerMidpoint => "bin_midpoint",
        }
    }
}

fn integer_midpoint_offset(step: f32) -> f32 {
    // A nonzero bin of width n holds n integers starting at the bin edge.
    // Pick the middle one, rounding half-integer ties toward zero.
    ((step - 1.0) * 0.5).floor()
}

#[expect(
    clippy::cast_precision_loss,
    reason = "reconstructed coefficients use the unquantized f32 domain"
)]
pub(super) fn reconstruct(bin: i32, step: f32, reconstruction: Reconstruction) -> f32 {
    let value = bin as f32;
    match reconstruction {
        Reconstruction::Edge => value * step,
        Reconstruction::Midpoint => (value + 0.5 * bin.signum() as f32) * step,
        Reconstruction::IntegerMidpoint if bin != 0 => {
            value * step + integer_midpoint_offset(step).copysign(value)
        }
        Reconstruction::IntegerMidpoint => 0.0,
    }
}

struct ControlledDecoder {
    workspace: J2kCodeBlockDecodeWorkspace,
    reconstruction: Reconstruction,
}

impl HtCodeBlockDecoder for ControlledDecoder {
    fn decode_j2k_code_block_with_reconstruction(
        &mut self,
        job: J2kCodeBlockDecodeJob<'_>,
        output: &mut [f32],
        _reconstruction: J2kClassicReconstruction,
    ) -> j2k_native::Result<bool> {
        if matches!(self.reconstruction, Reconstruction::Midpoint) {
            decode_j2k_code_block_scalar_with_workspace_midpoint(job, output, &mut self.workspace)?;
        } else {
            decode_j2k_code_block_scalar_with_workspace(job, output, &mut self.workspace)?;
            if matches!(self.reconstruction, Reconstruction::IntegerMidpoint) {
                let offset = integer_midpoint_offset(job.dequantization_step);
                for row in output
                    .chunks_mut(job.output_stride)
                    .take(job.height as usize)
                {
                    for value in &mut row[..job.width as usize] {
                        if *value != 0.0 {
                            *value += offset.copysign(*value);
                        }
                    }
                }
            }
        }
        Ok(true)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "rounded plane samples clip to the layout depth before packing"
)]
pub(super) fn decode(
    layout: &Layout,
    encoded: &[u8],
    reconstruction: Reconstruction,
) -> Result<Vec<u8>> {
    let image = Image::new(encoded, &DecodeSettings::strict())?;
    let mut context = DecoderContext::default();
    let decoded = image.decode_components_with_ht_decoder(
        &mut context,
        &mut ControlledDecoder {
            workspace: J2kCodeBlockDecodeWorkspace::default(),
            reconstruction,
        },
    )?;
    let components = layout.components;
    let depth = layout.depth;
    let sample_bytes = usize::from(depth.div_ceil(8));
    let pixel_bytes = components * sample_bytes;
    let sample_count = usize::try_from(u64::from(layout.width) * u64::from(layout.height))
        .map_err(|_| {
            "decoded image layout is too large for the harness output buffer".to_string()
        })?;
    let max_value = (1_i64 << depth) - 1;
    let dimensions = (layout.width, layout.height);
    if decoded.dimensions() != dimensions || decoded.planes().len() != components {
        return Err("decoded image layout differs from the input".into());
    }
    let mut output = vec![0; sample_count * pixel_bytes];
    for (channel, plane) in decoded.planes().iter().enumerate() {
        if plane.dimensions() != dimensions
            || plane.samples().len() != sample_count
            || plane.bit_depth() != depth
            || plane.signed()
        {
            return Err("decoded component layout differs from the input".into());
        }
        let offset = channel * sample_bytes;
        for (&value, pixel) in plane
            .samples()
            .iter()
            .zip(output.chunks_exact_mut(pixel_bytes))
        {
            let sample = i64::from(value.round() as i32).clamp(0, max_value);
            pixel[offset..offset + sample_bytes]
                .copy_from_slice(&(sample as u32).to_le_bytes()[..sample_bytes]);
        }
    }
    Ok(output)
}
