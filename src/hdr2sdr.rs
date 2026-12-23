//! Automatic HDR → SDR output for ordinary screens.
//!
//! The product rule is that colour correctness is not an expert toggle: when
//! a source carries PQ or HLG high-dynamic-range video and the app is about to
//! re-encode it into the ordinary BT.709 SDR deliverable users expect, the
//! worker maps it automatically. SDR sources pass through untouched.
//!
//! The bundled FFmpeg is the CPU-only zimg (`zscale`) + `tonemap` build. The
//! chain below decodes the HDR transfer to scene/display-referred linear light
//! in planar float RGB, compresses highlights with a Reinhard shoulder while
//! desaturating only extreme highlights toward white, narrows BT.2020 primaries
//! to BT.709 and re-encodes as limited range 8-bit YUV 4:2:0 tagged BT.709.
//! This is deliberately a fixed, deterministic offline transform; it is not a
//! real-time display algorithm and it does not claim to be the ITU BT.2390
//! EETF. A libplacebo engine can replace the filter text later without
//! changing the policy or the QC.
//!
//! Curve and threshold were chosen by reviewing real encoded comparisons, not
//! just single-frame previews. The earlier Möbius `desat=0` default flattened
//! the picture and sent bright neutral light to cream instead of white.
//! Experiments that pushed highlights harder (lower peak overrides or lower
//! desaturation thresholds) produced bright rims around glowing subjects and
//! lost highlight separation. The chosen Reinhard strength with a high (16)
//! desaturation threshold, driven by the signal's own peak metadata, was the
//! best reviewed balance of dark-tone contrast, white highlights and coloured
//! neon accents. Do not lower those knobs again without an A/B of the encoded
//! video, including edges around highlights.

use crate::ffmpeg::{pixel_format_bit_depth, VideoColorInfo};

/// Recognised HDR transfer families that can be converted safely.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HdrSource {
    /// SMPTE ST 2084 perceptual quantizer, usually HDR10 / HDR10+ base layer.
    Pq,
    /// ITU-R BT.2100 HLG (ARIB STD-B67).
    Hlg,
}

impl HdrSource {
    pub fn transfer_tag(self) -> &'static str {
        match self {
            HdrSource::Pq => "smpte2084",
            HdrSource::Hlg => "arib-std-b67",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            HdrSource::Pq => "HDR10 (PQ)",
            HdrSource::Hlg => "HLG",
        }
    }
}

/// What the worker must do with the first video stream it probed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HdrTreatment {
    /// Ordinary SDR or untagged material: keep the existing pipeline and its
    /// colour-fidelity gate unchanged.
    PassThrough,
    /// HDR signal recognised with trustworthy colour tags: map to SDR.
    ToneMap(HdrSource),
    /// Looks like HDR (or Dolby Vision) but cannot be converted correctly with
    /// the bundled engine. The task must fail with this plain-language reason
    /// rather than publishing mislabelled or wrongly coloured pixels.
    Unsupported(String),
}

/// Decide automatically from the decoded first-frame properties. File names
/// and folder names are never consulted: real libraries mislabel both.
pub fn treatment(info: &VideoColorInfo) -> HdrTreatment {
    // Dolby Vision carries proprietary reshaping on top of the coded stream.
    // Profile 8.1 is dual-compatible: its base layer really is ordinary PQ
    // HDR10, so ignoring the RPU and mapping that base layer is safe. Profile
    // 5 (IPT, no HDR10-compatible base) and other profiles are refused by the
    // CPU engine instead of feeding them to a PQ formula that would be wrong.
    if let Some(profile) = info.dovi_profile {
        if profile != 8 {
            return HdrTreatment::Unsupported(format!(
                "Dolby Vision Profile {profile} 需要专门的杜比视界还原，当前自带引擎无法正确转换；为避免严重偏色，本文件未转换、未发布"
            ));
        }
        if let Some(compat) = info.dovi_compat_id {
            if compat != 1 {
                return HdrTreatment::Unsupported(format!(
                    "Dolby Vision Profile 8（compatibility id {compat}）不是 HDR10 兼容基础层，当前自带引擎无法正确转换；本文件未转换、未发布"
                ));
            }
        }
    }

    let transfer = info.transfer.as_deref();
    let Some(transfer) = transfer else {
        return if info.dovi_profile.is_some() {
            HdrTreatment::Unsupported("杜比视界流的色彩标签不完整，无法安全转换；本文件未转换、未发布".to_string())
        } else {
            HdrTreatment::PassThrough
        };
    };

    if !matches!(transfer, "smpte2084" | "arib-std-b67" | "smpte428") {
        return HdrTreatment::PassThrough;
    }

    // From here the source declares an HDR transfer. Never fall back to
    // pass-through with guessed tags: every prerequisite must be real.
    if transfer == "smpte428" {
        return HdrTreatment::Unsupported(format!(
            "检测到 {} HDR 传递特性，当前自动转换不支持该格式；本文件未转换、未发布",
            transfer
        ));
    }
    if info.primaries.as_deref() != Some("bt2020") {
        return HdrTreatment::Unsupported(format!(
            "检测到 HDR（{transfer}），但原片色域标签不是 BT.2020（{}），无法安全自动转换；本文件未转换、未发布",
            info.primaries.as_deref().unwrap_or("缺失")
        ));
    }
    if !matches!(info.space.as_deref(), Some("bt2020nc" | "bt2020c")) {
        return HdrTreatment::Unsupported(format!(
            "检测到 HDR（{transfer}），但原片色彩矩阵无法识别（{}），无法安全自动转换；本文件未转换、未发布",
            info.space.as_deref().unwrap_or("缺失")
        ));
    }
    if let Some(range) = info.range.as_deref() {
        if range != "tv" {
            return HdrTreatment::Unsupported(format!(
                "检测到 HDR（{transfer}），但原片不是标准的 limited range（{range}），当前引擎无法保证正确转换；本文件未转换、未发布"
            ));
        }
    }
    if let Some(pix) = info.pix_fmt.as_deref() {
        match pixel_format_bit_depth(pix) {
            Some(depth) if depth >= 10 => {}
            Some(depth) => {
                return HdrTreatment::Unsupported(format!(
                    "检测到 HDR 标签，但画面实际只有 {depth}-bit（{pix}），疑似标记错误，无法安全自动转换；本文件未转换、未发布"
                ));
            }
            None => {
                return HdrTreatment::Unsupported(format!(
                    "检测到 HDR，但无法确认画面位深（{pix}），无法安全自动转换；本文件未转换、未发布"
                ));
            }
        }
    }

    match transfer {
        "smpte2084" => HdrTreatment::ToneMap(HdrSource::Pq),
        "arib-std-b67" => HdrTreatment::ToneMap(HdrSource::Hlg),
        _ => unreachable!("HDR transfer was filtered above"),
    }
}

/// Reference white used by the tone mapper's `peak` and `desat` units.
const SDR_REFERENCE_WHITE_NITS: f64 = 100.0;

fn positive_number_after(text: &str, label: &str) -> Option<f64> {
    let rest = text.split_once(label)?.1.trim_start();
    let number: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let value: f64 = number.parse().ok()?;
    (value.is_finite() && value > 0.0).then_some(value)
}

/// Signal peak in the linear-light units expected by FFmpeg's `tonemap`
/// filter: multiples of the 100 cd/m² SDR reference white.
///
/// The approved Reinhard result needs this value explicitly. FFmpeg's own
/// "automatic" peak currently uses a different reference-white convention and
/// visibly changes the picture. Prefer the real content light level, then the
/// mastering-display maximum, and only then the format's nominal peak.
/// Bounding it to plausible HDR signal levels also keeps corrupt metadata from
/// turning the transform black or blowing it out.
fn signal_peak(info: &VideoColorInfo, source: HdrSource) -> f64 {
    let content_peak = info.content_light.as_deref().and_then(|text| positive_number_after(text, "MaxCLL="));
    let mastering_peak = info.mastering.as_deref().and_then(|text| positive_number_after(text, "max_luminance="));
    let nits = content_peak.or(mastering_peak).unwrap_or(match source {
        HdrSource::Pq => 10_000.0,
        HdrSource::Hlg => 1_000.0,
    });
    (nits / SDR_REFERENCE_WHITE_NITS).clamp(1.0, 100.0)
}

/// FFmpeg `-vf` chain for one HDR source. Kept as one string with no shell
/// quoting so it composes with trim/scale/subtitle filters as a single graph.
///
/// Fixed target: SDR BT.709 primaries and matrix, limited range, 8-bit 4:2:0.
/// The operator is Reinhard strength m=2. FFmpeg's `param` is transformed as
/// m=(1-param)/param, hence 1/3 is passed. `desat=16` leaves ordinary colours
/// and saturated lamps alone while pushing only extreme highlights toward
/// white. The rational shoulder keeps tonal separation better than Möbius
/// here without the bright rims produced by more aggressive peak/threshold
/// experiments. `peak` is explicit and comes from real source metadata; never
/// override it downward merely to brighten the image.
pub fn tone_map_filter(source: HdrSource, info: &VideoColorInfo) -> String {
    let tin = source.transfer_tag();
    let peak = signal_peak(info, source);
    format!(
        "zscale=tin={tin}:min=bt2020nc:pin=bt2020:rin=tv:t=linear:npl=100,\
         format=gbrpf32le,\
         tonemap=tonemap=reinhard:param=0.333333:desat=16:peak={peak},\
         zscale=t=bt709:m=bt709:r=tv:p=bt709,\
         format=yuv420p,\
         sidedata=mode=delete:type=MASTERING_DISPLAY_METADATA,\
         sidedata=mode=delete:type=CONTENT_LIGHT_LEVEL,\
         sidedata=mode=delete:type=DYNAMIC_HDR_PLUS,\
         sidedata=mode=delete:type=DOVI_RPU_BUFFER,\
         sidedata=mode=delete:type=DOVI_METADATA"
    )
}

/// Encoder/output options that explicitly stamp the SDR deliverable instead
/// of forwarding or copying the HDR source's tags.
pub fn sdr_output_tag_args() -> Vec<String> {
    vec![
        "-color_range".into(), "tv".into(),
        "-colorspace".into(), "bt709".into(),
        "-color_primaries".into(), "bt709".into(),
        "-color_trc".into(), "bt709".into(),
    ]
}

/// Publish gate for a tone-mapped deliverable. The picture must carry ordinary
/// SDR BT.709 tags at 8-bit or deeper and no longer advertise any HDR static,
/// dynamic or Dolby Vision metadata. An empty vector means the transform is
/// proven at the container/frame level; any issue blocks publication.
pub fn sdr_output_issues(output: &VideoColorInfo) -> Vec<String> {
    let mut issues = Vec::new();
    let expected: [(&str, &str, Option<&str>); 4] = [
        ("color_range", "tv", output.range.as_deref()),
        ("colorspace", "bt709", output.space.as_deref()),
        ("color_primaries", "bt709", output.primaries.as_deref()),
        ("color_transfer", "bt709", output.transfer.as_deref()),
    ];
    for (label, want, got) in expected {
        if got != Some(want) {
            issues.push(format!("{label} expected {want}, got {}", got.unwrap_or("missing")));
        }
    }
    match output.pix_fmt.as_deref() {
        Some(pix) => match pixel_format_bit_depth(pix) {
            Some(depth) if depth >= 8 => {}
            Some(depth) => issues.push(format!("SDR output picture is only {depth}-bit ({pix})")),
            None => issues.push(format!("cannot confirm SDR output bit depth for pixel format {pix}")),
        },
        None => issues.push("SDR output pixel format is missing".into()),
    }
    if output.mastering.is_some() {
        issues.push("HDR mastering display metadata survived into the SDR output".into());
    }
    if output.content_light.is_some() {
        issues.push("HDR content light metadata survived into the SDR output".into());
    }
    if output.hdr10_plus {
        issues.push("HDR10+ dynamic metadata survived into the SDR output".into());
    }
    if let Some(profile) = output.dovi_profile {
        issues.push(format!("Dolby Vision configuration record (profile {profile}) survived into the SDR output"));
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pq() -> VideoColorInfo {
        VideoColorInfo {
            pix_fmt: Some("yuv420p10le".into()),
            range: Some("tv".into()),
            space: Some("bt2020nc".into()),
            primaries: Some("bt2020".into()),
            transfer: Some("smpte2084".into()),
            ..Default::default()
        }
    }

    #[test]
    fn sdr_and_untagged_sources_pass_through_untouched() {
        assert_eq!(treatment(&VideoColorInfo::default()), HdrTreatment::PassThrough);
        let sdr = VideoColorInfo {
            pix_fmt: Some("yuv420p".into()),
            range: Some("tv".into()),
            space: Some("bt709".into()),
            primaries: Some("bt709".into()),
            transfer: Some("bt709".into()),
            ..Default::default()
        };
        assert_eq!(treatment(&sdr), HdrTreatment::PassThrough);
    }

    #[test]
    fn pq_and_hlg_are_mapped_automatically() {
        let p = pq();
        assert_eq!(treatment(&p), HdrTreatment::ToneMap(HdrSource::Pq));
        let hlg = VideoColorInfo { transfer: Some("arib-std-b67".into()), ..pq() };
        assert_eq!(treatment(&hlg), HdrTreatment::ToneMap(HdrSource::Hlg));
    }

    #[test]
    fn hdr10_plus_base_layer_maps_as_pq_and_dynamic_metadata_does_not_change_policy() {
        let hdr10plus = VideoColorInfo { hdr10_plus: true, ..pq() };
        assert_eq!(treatment(&hdr10plus), HdrTreatment::ToneMap(HdrSource::Pq));
    }

    #[test]
    fn dolby_vision_profile5_and_non_compatible_profiles_are_refused_not_miscoloured() {
        let p5 = VideoColorInfo { dovi_profile: Some(5), dovi_compat_id: Some(0), transfer: None, primaries: None, space: None, range: Some("pc".into()), ..pq() };
        match treatment(&p5) {
            HdrTreatment::Unsupported(msg) => assert!(msg.contains("Profile 5"), "{msg}"),
            other => panic!("profile 5 must be refused, got {other:?}"),
        }
        let p8_incompatible = VideoColorInfo { dovi_profile: Some(8), dovi_compat_id: Some(4), ..pq() };
        assert!(matches!(treatment(&p8_incompatible), HdrTreatment::Unsupported(_)));
        let p8_hdr10 = VideoColorInfo { dovi_profile: Some(8), dovi_compat_id: Some(1), ..pq() };
        assert_eq!(treatment(&p8_hdr10), HdrTreatment::ToneMap(HdrSource::Pq));
    }

    #[test]
    fn hdr_with_missing_or_contradictory_tags_fails_safe() {
        for broken in [
            VideoColorInfo { primaries: Some("bt709".into()), ..pq() },
            VideoColorInfo { space: None, ..pq() },
            VideoColorInfo { range: Some("pc".into()), ..pq() },
            VideoColorInfo { pix_fmt: Some("yuv420p".into()), ..pq() },
            VideoColorInfo { transfer: Some("smpte428".into()), ..pq() },
        ] {
            assert!(matches!(treatment(&broken), HdrTreatment::Unsupported(_)), "{broken:?}");
        }
    }

    #[test]
    fn tone_map_chain_declares_linear_float_rgb_then_bt709_limited_8bit() {
        let info = VideoColorInfo {
            content_light: Some("MaxCLL=4000, MaxFALL=1200".into()),
            mastering: Some("has_luminance:1 min_luminance=0.000100, max_luminance=4000.000000".into()),
            ..pq()
        };
        let pq_chain = tone_map_filter(HdrSource::Pq, &info);
        for part in ["zscale=tin=smpte2084", "min=bt2020nc", "pin=bt2020", "rin=tv", "t=linear", "npl=100", "format=gbrpf32le", "tonemap=tonemap=reinhard:param=0.333333:desat=16:peak=40", "t=bt709", "m=bt709", "r=tv", "p=bt709", "format=yuv420p"] {
            assert!(pq_chain.contains(part), "missing {part} in {pq_chain}");
        }
        for leftover in ["MASTERING_DISPLAY_METADATA", "CONTENT_LIGHT_LEVEL", "DYNAMIC_HDR_PLUS", "DOVI_RPU_BUFFER", "DOVI_METADATA"] {
            assert!(pq_chain.contains(&format!("sidedata=mode=delete:type={leftover}")), "must strip {leftover}");
        }
        assert!(tone_map_filter(HdrSource::Hlg, &info).contains("zscale=tin=arib-std-b67"));
    }

    #[test]
    fn reinhard_peak_uses_real_metadata_and_never_a_hardcoded_display_ceiling() {
        let master_only = VideoColorInfo {
            mastering: Some("has_luminance:1 min_luminance=0.000100, max_luminance=1000.000000".into()),
            ..pq()
        };
        assert_eq!(signal_peak(&master_only, HdrSource::Pq), 10.0);
        let cll_wins = VideoColorInfo {
            content_light: Some("MaxCLL=1000, MaxFALL=400".into()),
            mastering: Some("max_luminance=4000.000000".into()),
            ..pq()
        };
        assert_eq!(signal_peak(&cll_wins, HdrSource::Pq), 10.0);
        let cll = VideoColorInfo { content_light: Some("MaxCLL=2500, MaxFALL=300".into()), ..pq() };
        assert!(tone_map_filter(HdrSource::Pq, &cll).contains(":peak=25,"));
        assert_eq!(signal_peak(&pq(), HdrSource::Pq), 100.0, "missing metadata falls back to the PQ signal maximum");
        let hlg = VideoColorInfo { transfer: Some("arib-std-b67".into()), ..pq() };
        assert_eq!(signal_peak(&hlg, HdrSource::Hlg), 10.0, "missing metadata falls back to the HLG nominal peak");
        let bad = VideoColorInfo { content_light: Some("MaxCLL=0, MaxFALL=0".into()), mastering: Some("max_luminance=99999999.0".into()), ..pq() };
        assert_eq!(signal_peak(&bad, HdrSource::Pq), 100.0, "zero/absurd metadata is ignored or bounded");
    }

    #[test]
    fn sdr_gate_requires_bt709_8bit_and_no_hdr_leftovers() {
        let good = VideoColorInfo {
            pix_fmt: Some("yuv420p".into()),
            range: Some("tv".into()),
            space: Some("bt709".into()),
            primaries: Some("bt709".into()),
            transfer: Some("bt709".into()),
            ..Default::default()
        };
        assert!(sdr_output_issues(&good).is_empty());

        let still_hdr = VideoColorInfo { transfer: Some("smpte2084".into()), primaries: Some("bt2020".into()), space: Some("bt2020nc".into()), ..good.clone() };
        assert!(sdr_output_issues(&still_hdr).iter().any(|i| i.contains("color_transfer")));

        let leaked = VideoColorInfo { mastering: Some("x".into()), content_light: Some("MaxCLL=1".into()), hdr10_plus: true, dovi_profile: Some(8), ..good.clone() };
        let issues = sdr_output_issues(&leaked);
        for needle in ["mastering", "content light", "HDR10+", "Dolby Vision"] {
            assert!(issues.iter().any(|i| i.contains(needle)), "missing {needle}: {issues:?}");
        }

        let unknown_format = VideoColorInfo { pix_fmt: Some("madeup9".into()), ..good.clone() };
        assert!(sdr_output_issues(&unknown_format).iter().any(|i| i.contains("cannot confirm SDR output bit depth")), "{unknown_format:?}");
        let missing_format = VideoColorInfo { pix_fmt: None, ..good };
        assert!(sdr_output_issues(&missing_format).iter().any(|i| i.contains("pixel format is missing")), "{missing_format:?}");
    }
}
