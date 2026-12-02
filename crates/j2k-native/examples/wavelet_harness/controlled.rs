// SPDX-License-Identifier: MIT OR Apache-2.0

use j2k_native::{
    decode_j2k_code_block_scalar_with_workspace, irreversible_quantization_step_for_subband,
    DecodeSettings, DecoderContext, HtCodeBlockDecoder, Image,
    IrreversibleQuantizationSubbandScales, J2kClassicReconstruction, J2kCodeBlockDecodeJob,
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

pub(super) fn profile(
    source: &Source,
    bit_depth: u8,
    levels: u8,
    step: f32,
) -> Result<Vec<Vec<f32>>> {
    let levels = levels.min(j2k_types::encode_geometry::maximum_decomposition_levels(
        source.width,
        source.height,
    ));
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
    Ok(vec![weights; usize::from(source.color.channel_count())])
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
    // The 9/7 encoder writes a QCC for each row of the profile. For this
    // experiment all components share the QCD, so omit the duplicate markers
    // before counting bytes. This leaves the tile-part lengths unchanged.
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

#[derive(Default)]
struct BinEdgeDecoder(J2kCodeBlockDecodeWorkspace);

impl HtCodeBlockDecoder for BinEdgeDecoder {
    fn decode_j2k_code_block_with_reconstruction(
        &mut self,
        job: J2kCodeBlockDecodeJob<'_>,
        output: &mut [f32],
        _reconstruction: J2kClassicReconstruction,
    ) -> j2k_native::Result<bool> {
        decode_j2k_code_block_scalar_with_workspace(job, output, &mut self.0)?;
        Ok(true)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "rounded plane samples clip to the layout depth before packing"
)]
pub(super) fn decode(layout: &Layout, encoded: &[u8]) -> Result<Vec<u8>> {
    let image = Image::new(encoded, &DecodeSettings::strict())?;
    let mut context = DecoderContext::default();
    let decoded =
        image.decode_components_with_ht_decoder(&mut context, &mut BinEdgeDecoder::default())?;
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
