//! Real-FFmpeg acceptance checks for automatic HDR → SDR.
//! Run with:
//! `cargo test --offline --locked --test hdr2sdr_e2e -- --ignored --nocapture --test-threads=1`
//!
//! The synthetic PQ bars encode known absolute luminances as real limited-range
//! 10-bit PQ code values inside BT.2020 HEVC. The worker receives no colour
//! option at all: it must recognise the stream and publish ordinary SDR.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use anque_video_converter::ffmpeg::{self, color_fidelity_issues, count_video_frames};
use anque_video_converter::formats::{template_by_id, FileNameMode, OutputTemplate, ProResProfile, Quality, Resolution};
use anque_video_converter::hdr2sdr::{self, sdr_output_issues, HdrSource, HdrTreatment};
use anque_video_converter::p0::{AudioFormat, OutputContent};
use anque_video_converter::worker::{self, BatchJob, FailKind, FileOutcome, WorkerEvent};

static N: AtomicU32 = AtomicU32::new(0);

fn scratch(tag: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("anque-hdr2sdr-e2e-{}-{tag}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn ffmpeg() -> String {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor").join("ffmpeg").join("ffmpeg.exe");
    if vendor.is_file() {
        return vendor.to_string_lossy().into_owned();
    }
    std::env::var("ANQUE_TEST_FFMPEG").expect("set ANQUE_TEST_FFMPEG to an ffmpeg binary")
}

fn run_ff(ff: &str, args: &[&str]) {
    let out = Command::new(ff).args(args).output().expect("run ffmpeg");
    assert!(out.status.success(), "ffmpeg {:?} failed:\n{}", args, String::from_utf8_lossy(&out.stderr));
}

fn job_for(ff: &str, sources: &[PathBuf], out_dir: &Path, template: &'static OutputTemplate, backend: &str) -> BatchJob {
    fs::create_dir_all(out_dir).unwrap();
    let final_path = out_dir.join(format!("clip{}", template.extension()));
    BatchJob {
        batch_id: 1,
        ffmpeg: ff.to_string(),
        backend_key: backend.to_string(),
        template,
        quality: Quality::Medium,
        target_size_mib: None,
        merge: false,
        prores_profile: ProResProfile::DEFAULT,
        resolution: Resolution::Source,
        file_name_mode: FileNameMode::Original,
        concurrency: 1,
        verify_output_integrity: true,
        output_dir: out_dir.to_string_lossy().into_owned(),
        sources: sources.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
        finals: vec![final_path.to_string_lossy().into_owned()],
        output_content: OutputContent::FullVideo,
        audio_format: AudioFormat::M4a,
        remux_only: false,
        loudness: false,
        copy_video_stream: false,
        extras: Vec::new(),
    }
}

/// Returns the published path (if any), any failure, and every colour-feedback
/// event the worker emitted.
fn run_job(job: BatchJob) -> (Result<String, (FailKind, String)>, Vec<HdrSource>) {
    let (control, rx) = worker::spawn_batch(job);
    let mut reported: Option<Result<String, (FailKind, String)>> = None;
    let mut adapted = Vec::new();
    loop {
        match rx.recv_timeout(Duration::from_secs(240)).expect("worker reports within 240 s") {
            WorkerEvent::ColorAdapted { source, .. } => adapted.push(source),
            WorkerEvent::FileFinished { outcome: FileOutcome::Done { final_path }, .. } => reported = Some(Ok(final_path)),
            WorkerEvent::FileFinished { outcome: FileOutcome::Failed { kind, detail }, .. } => reported = Some(Err((kind, detail))),
            WorkerEvent::FileFinished { outcome: FileOutcome::Canceled, .. } => panic!("unexpected cancel"),
            WorkerEvent::AllFinished { stopped, .. } => {
                assert!(!stopped);
                break;
            }
            _ => {}
        }
    }
    drop(control);
    (reported.expect("one file outcome"), adapted)
}

/// 160×90, 25 fps HDR clip with five neutral vertical bars at 10 / 100 / 203 /
/// 1000 / 4000 cd/m². PQ code values are real ST 2084 inverse-EOTF values in
/// 10-bit limited range; neutral chroma is centred. Real HEVC Main10, real
/// BT.2020/PQ tags and (for PQ) HDR10 static mastering metadata.
fn make_pq_bars_source(ff: &str, dir: &Path) -> PathBuf {
    let out = dir.join("pq bars.mp4");
    let out_s = out.to_string_lossy().into_owned();
    let lum = "if(lt(X,32),326,if(lt(X,64),509,if(lt(X,96),573,if(lt(X,128),723,855))))";
    let graph = format!("nullsrc=s=160x90:r=25:d=2,format=yuv420p10le,geq=lum='{lum}':cb=512:cr=512");
    run_ff(ff, &[
        "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", &graph,
        "-c:v", "libx265", "-preset", "ultrafast", "-pix_fmt", "yuv420p10le",
        "-x265-params", "log-level=error:hdr10=1:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1):max-cll=1000,400",
        "-an", "-color_range", "tv", "-colorspace", "bt2020nc", "-color_primaries", "bt2020", "-color_trc", "smpte2084",
        "-f", "mp4", &out_s,
    ]);
    out
}

/// 1 s ordinary SDR H.264 clip: solid green with a real yuv420p BT.709 tag.
fn make_sdr_clip(ff: &str, dir: &Path) -> PathBuf {
    let out = dir.join("sdr green.mp4");
    let out_s = out.to_string_lossy().into_owned();
    run_ff(ff, &[
        "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", "color=c=green:s=160x90:r=25:d=1",
        "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
        "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709",
        "-an", &out_s,
    ]);
    out
}

fn decode_first_frame_yuv(ff: &str, media: &Path, dir: &Path, tag: &str) -> Vec<u8> {
    let raw = dir.join(format!("{tag}.yuv"));
    let raw_s = raw.to_string_lossy().into_owned();
    let media_s = media.to_string_lossy().into_owned();
    run_ff(ff, &[
        "-hide_banner", "-loglevel", "error", "-y", "-i", &media_s,
        "-map", "0:v:0", "-frames:v", "1", "-pix_fmt", "yuv420p", "-f", "rawvideo", &raw_s,
    ]);
    fs::read(&raw).unwrap()
}

#[test]
#[ignore = "real HEVC HDR source + real H.264 CPU encode; roughly 2-8 s"]
fn pq_hdr_source_is_automatically_tone_mapped_to_sdr_without_any_user_option() {
    let ff = ffmpeg();
    let dir = scratch("pq");
    let source = make_pq_bars_source(&ff, &dir);
    let src_color = ffmpeg::probe_video_color(&ff, &source.to_string_lossy()).expect("source colour");
    assert!(src_color.is_hdr(), "{src_color:?}");
    assert_eq!(hdr2sdr::treatment(&src_color), HdrTreatment::ToneMap(HdrSource::Pq));

    // Before encoding, prove the source bars really carry five distinct PQ
    // levels (the synthetic fixture is not merely tagged SDR test bars).
    let src_raw = decode_first_frame_yuv(&ff, &source, &dir, "src");
    let source_y: Vec<u8> = [16usize, 48, 80, 112, 144].iter().map(|x| src_raw[45 * 160 + x]).collect();
    assert!(source_y.windows(2).all(|w| w[0] < w[1]), "source bars must ascend: {source_y:?}");
    // Decoded through the same 8-bit raw readout as the output; the encoded
    // source itself is 10-bit HEVC Main10 (asserted from its decoded format).
    assert_eq!(src_color.pix_fmt.as_deref(), Some("yuv420p10le"), "{src_color:?}");
    assert!(source_y[0] < 100 && source_y[4] > 200, "source is a real wide-range HDR stair: {source_y:?}");

    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let job = job_for(&ff, std::slice::from_ref(&source), &out_dir, template, "h264_cpu");
    let (result, adapted) = run_job(job);
    let output = PathBuf::from(result.expect("automatic HDR → SDR encode succeeds"));
    assert_eq!(adapted, vec![HdrSource::Pq], "the row/log feedback must say HDR was adapted automatically");

    let out_color = ffmpeg::probe_video_color(&ff, &output.to_string_lossy()).expect("output colour");
    let issues = sdr_output_issues(&out_color);
    assert!(issues.is_empty(), "{issues:?}\n{out_color:?}");
    assert!(!out_color.is_hdr());
    assert_eq!(ffmpeg::pixel_format_bit_depth(out_color.pix_fmt.as_deref().unwrap()), Some(8), "{out_color:?}");
    assert!(out_color.mastering.is_none() && out_color.content_light.is_none(), "{out_color:?}");
    assert_eq!(count_video_frames(&ff, &output.to_string_lossy()).unwrap(), count_video_frames(&ff, &source.to_string_lossy()).unwrap());

    // Pixel-level proof: the decoded SDR luma must rise monotonically with
    // source luminance, compress the 1000→4000 nit highlights instead of hard
    // clipping them to white, and keep neutral grey neutral (no chroma cast).
    let raw = decode_first_frame_yuv(&ff, &output, &dir, "out");
    assert!(raw.len() >= 160 * 90 * 3 / 2);
    let y: Vec<u8> = [16usize, 48, 80, 112, 144].iter().map(|x| raw[45 * 160 + x]).collect();
    assert!(y.windows(2).all(|w| w[0] < w[1]), "mapped SDR bars must stay monotonic, got {y:?}");
    assert!(y[0] > 16 && y[0] < 170, "10 nit shadow must be lifted above video black without washing out: {y:?}");
    assert!(y[2] > 180 && y[2] < 240, "203 nit HDR reference white must land near SDR white: {y:?}");
    // The approved Reinhard shoulder is intentionally brighter in highlights
    // than the rejected Möbius default: 1000 nits lands very near white (243)
    // and the out-of-metadata 4000-nit bar still rolls off (251) below clipping.
    assert!(y[4] < 254, "4000 nit highlight must roll off below clipping white, got {y:?}");
    assert!(y[4] - y[3] < 16, "1000→4000 nit highlights must be compressed, got {y:?}");
    assert!(y[4] - y[0] < 200 && y[4] - y[0] > 80, "mapped range should be SDR-scale, got {y:?}");
    // 4:2:0 layout: Y 160×90, then U and V planes each 80×45. Sample the
    // chroma row matching the frame's vertical centre.
    let (y_size, chroma_size, chroma_row) = (160usize * 90, 80usize * 45, 22usize);
    for x in [16usize, 48, 80, 112, 144] {
        let u = raw[y_size + chroma_row * 80 + x / 2];
        let v = raw[y_size + chroma_size + chroma_row * 80 + x / 2];
        assert!(u.abs_diff(128) <= 2, "neutral gray gained a U chroma cast: U={u} at x={x}");
        assert!(v.abs_diff(128) <= 2, "neutral gray gained a V chroma cast: V={v} at x={x}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real HEVC HDR source + real H.264 CPU encode; roughly 2-8 s"]
fn hlg_source_is_also_recognised_and_mapped_automatically_to_sdr() {
    let ff = ffmpeg();
    let dir = scratch("hlg");
    let source = dir.join("hlg bars.mp4");
    let source_s = source.to_string_lossy().into_owned();
    // HLG is scene-referred; distinct legal 10-bit limited-range signal codes
    // are enough here to prove the HLG path executes and retags to SDR.
    let lum = "if(lt(X,32),300,if(lt(X,64),400,if(lt(X,96),500,if(lt(X,128),600,750))))";
    let graph = format!("nullsrc=s=160x90:r=25:d=2,format=yuv420p10le,geq=lum='{lum}':cb=512:cr=512");
    run_ff(&ff, &[
        "-hide_banner", "-loglevel", "error", "-y",
        "-f", "lavfi", "-i", &graph,
        "-c:v", "libx265", "-preset", "ultrafast", "-pix_fmt", "yuv420p10le",
        "-x265-params", "log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc",
        "-an", "-color_range", "tv", "-colorspace", "bt2020nc", "-color_primaries", "bt2020", "-color_trc", "arib-std-b67",
        "-f", "mp4", &source_s,
    ]);
    let src_color = ffmpeg::probe_video_color(&ff, &source_s).expect("source colour");
    assert_eq!(src_color.transfer.as_deref(), Some("arib-std-b67"), "{src_color:?}");
    assert_eq!(hdr2sdr::treatment(&src_color), HdrTreatment::ToneMap(HdrSource::Hlg));

    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let job = job_for(&ff, std::slice::from_ref(&source), &out_dir, template, "h264_cpu");
    let (result, adapted) = run_job(job);
    let output = PathBuf::from(result.expect("HLG source maps automatically to SDR"));
    assert_eq!(adapted, vec![HdrSource::Hlg]);
    let out_color = ffmpeg::probe_video_color(&ff, &output.to_string_lossy()).expect("output colour");
    assert!(sdr_output_issues(&out_color).is_empty(), "{out_color:?}");
    assert!(!out_color.is_hdr());
    let raw = decode_first_frame_yuv(&ff, &output, &dir, "out");
    let y: Vec<u8> = [16usize, 48, 80, 112, 144].iter().map(|x| raw[45 * 160 + x]).collect();
    assert!(y.windows(2).all(|w| w[0] < w[1]), "HLG bars must map to ascending SDR luma: {y:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real HEVC HDR source + real sampled H.264 CPU trial encode; roughly 1-5 s"]
fn hdr_size_estimate_samples_the_mapped_sdr_picture_and_produces_a_real_measurement() {
    let ff = ffmpeg();
    let dir = scratch("estimate");
    let source = make_pq_bars_source(&ff, &dir);
    let req = anque_video_converter::estimate::EstimateRequest {
        key: "hdr-estimate".into(),
        ffmpeg: ff.clone(),
        source: source.to_string_lossy().into_owned(),
        backend_key: "h264_cpu".into(),
        template_id: "h264-mp4".into(),
        quality: Quality::Medium,
        resolution: Resolution::Source,
        window: None,
    };
    let cancel = anque_video_converter::estimate::JobCancel::new();
    let estimate = anque_video_converter::estimate::estimate_sample(&req, &cancel).expect("HDR trial encode succeeds through automatic mapping");
    assert_eq!(estimate.key, "hdr-estimate");
    assert!(estimate.sample_bytes > 0 && estimate.estimated_bytes >= estimate.sample_bytes, "{estimate:?}");
    assert!((estimate.sample_secs - 1.5).abs() < 1e-6, "{estimate:?}");
    assert!(estimate.estimated_mib >= 1);
    // The estimator must not leave its private trial output in %TEMP%.
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real HEVC HDR source + real two-pass H.264 CPU encode; roughly 2-10 s"]
fn hdr_source_with_target_size_runs_both_passes_through_tone_mapping_and_publishes_sdr() {
    let ff = ffmpeg();
    let dir = scratch("target");
    let source = make_pq_bars_source(&ff, &dir);
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = job_for(&ff, std::slice::from_ref(&source), &out_dir, template, "h264_cpu");
    job.target_size_mib = Some(1);
    let (result, adapted) = run_job(job);
    let output = PathBuf::from(result.expect("target-size HDR encode succeeds through both mapped passes"));
    assert_eq!(adapted, vec![HdrSource::Pq]);
    let out_color = ffmpeg::probe_video_color(&ff, &output.to_string_lossy()).expect("output colour");
    assert!(sdr_output_issues(&out_color).is_empty(), "{out_color:?}");
    assert!(!out_color.is_hdr());
    assert!(fs::metadata(&output).unwrap().len() <= 1024 * 1024);
    assert_eq!(count_video_frames(&ff, &output.to_string_lossy()).unwrap(), count_video_frames(&ff, &source.to_string_lossy()).unwrap());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real H.264 SDR + HEVC HDR sources merged into one H.264 encode; roughly 3-10 s"]
fn mixed_sdr_then_hdr_merge_maps_only_the_hdr_segment_and_publishes_bt709_sdr() {
    let ff = ffmpeg();
    let dir = scratch("merge");
    let sdr = make_sdr_clip(&ff, &dir);
    let hdr = make_pq_bars_source(&ff, &dir);
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = job_for(&ff, &[sdr.clone(), hdr.clone()], &out_dir, template, "h264_cpu");
    job.merge = true;
    let (result, adapted) = run_job(job);
    let output = PathBuf::from(result.expect("mixed SDR+HDR merge succeeds"));
    assert_eq!(adapted, vec![HdrSource::Pq], "only the HDR segment triggers adaptation feedback");
    let out_color = ffmpeg::probe_video_color(&ff, &output.to_string_lossy()).expect("merged output colour");
    assert!(sdr_output_issues(&out_color).is_empty(), "merged output must be ordinary SDR: {out_color:?}");
    assert!(!out_color.is_hdr());
    // 1 s SDR at 25 fps + 2 s HDR at 25 fps → about 75 frames; every segment kept.
    let frames = count_video_frames(&ff, &output.to_string_lossy()).unwrap();
    assert!((74..=76).contains(&frames), "unexpected merged frame count {frames}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "real SDR H.264 encode; roughly 1-3 s"]
fn sdr_source_is_untouched_and_never_claims_hdr_was_adapted() {
    let ff = ffmpeg();
    let dir = scratch("sdr");
    let source = make_sdr_clip(&ff, &dir);
    let src_color = ffmpeg::probe_video_color(&ff, &source.to_string_lossy()).expect("source colour");
    assert_eq!(hdr2sdr::treatment(&src_color), HdrTreatment::PassThrough);
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let job = job_for(&ff, std::slice::from_ref(&source), &out_dir, template, "h264_cpu");
    let (result, adapted) = run_job(job);
    let output = PathBuf::from(result.expect("SDR encode succeeds"));
    assert!(adapted.is_empty(), "SDR must not show an HDR-adapted feedback badge");
    let out_color = ffmpeg::probe_video_color(&ff, &output.to_string_lossy()).expect("output colour");
    // Old fidelity contract still applies to untouched SDR: whatever colour
    // properties the source carried survive unchanged.
    assert!(!out_color.is_hdr());
    let issues = color_fidelity_issues(&src_color, &out_color);
    assert!(issues.is_empty(), "SDR must not enter the HDR transform or its SDR-stamp path: {issues:?}\nsource={src_color:?}\noutput={out_color:?}");
    assert!(adapted.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs ANQUE_HDR_SAMPLE set to a real HDR video file; optional local acceptance probe"]
fn real_library_hdr_sample_maps_to_sdr_when_anque_hdr_sample_is_set() {
    let Ok(sample) = std::env::var("ANQUE_HDR_SAMPLE") else {
        eprintln!("skip: ANQUE_HDR_SAMPLE not set");
        return;
    };
    let source = PathBuf::from(sample);
    assert!(source.is_file(), "ANQUE_HDR_SAMPLE does not exist");
    let ff = ffmpeg();
    let src_color = ffmpeg::probe_video_color(&ff, &source.to_string_lossy()).expect("source colour");
    assert_eq!(hdr2sdr::treatment(&src_color), HdrTreatment::ToneMap(HdrSource::Pq), "{src_color:?}");
    let dir = scratch("real");
    let template = template_by_id("h264-mp4").unwrap();
    let out_dir = dir.join("out");
    let mut job = job_for(&ff, std::slice::from_ref(&source), &out_dir, template, "h264_cpu");
    // Only the first 12 frames: the probe proves real UHD HDR10(+) decoding,
    // tone mapping, encoding, assembly and SDR QC without processing a film.
    job.resolution = Resolution::Hd720;
    job.extras = vec![anque_video_converter::p0::TaskExtras {
        trim: Some(anque_video_converter::p0::FrameRange::new(0, 11).unwrap()),
        ..Default::default()
    }];
    let (result, adapted) = run_job(job);
    let output = PathBuf::from(result.expect("real HDR sample maps automatically"));
    assert_eq!(adapted, vec![HdrSource::Pq]);
    let out_color = ffmpeg::probe_video_color(&ff, &output.to_string_lossy()).expect("output colour");
    assert!(sdr_output_issues(&out_color).is_empty(), "{out_color:?}");
    assert_eq!(count_video_frames(&ff, &output.to_string_lossy()).unwrap(), 12);
    let _ = fs::remove_dir_all(&dir);
}
