"""Tests for the parts of av1_batch_converter that do not need a window.

Run with:  python -m unittest discover -s tests -v
"""
import importlib.machinery
import importlib.util
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(HERE, "av1_batch_converter.pyw")


def load_module():
    """Import the .pyw as a module without running main()."""
    name = "av1_batch_converter_under_test"
    if name in sys.modules:
        return sys.modules[name]
    loader = importlib.machinery.SourceFileLoader(name, SRC)
    spec = importlib.util.spec_from_loader(name, loader)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    loader.exec_module(module)
    return module


mod = load_module()


def touch(path):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as handle:
        handle.write(b"\0")


class StringsTest(unittest.TestCase):
    def test_every_language_has_every_key(self):
        keys = set(mod.STRINGS["en"])
        for language, table in mod.STRINGS.items():
            self.assertEqual(set(table), keys, "%s does not match the English key set"
                             % language)

    def test_format_placeholders_match_across_languages(self):
        import re
        pattern = re.compile(r"\{(\w+)\}")
        for key, english in mod.STRINGS["en"].items():
            expected = set(pattern.findall(english))
            for language, table in mod.STRINGS.items():
                self.assertEqual(set(pattern.findall(table[key])), expected,
                                 "%s/%s uses different placeholders" % (language, key))

    def test_output_folder_strings_exist(self):
        for key in ("output_dir_choose", "output_dir_clear", "mb_output_failed_msg",
                    "list_stats", "list_running", "status_eta", "status_waiting"):
            self.assertIn(key, mod.STRINGS["en"])

    def test_no_required_wording(self):
        # The folder has a working default - don't nag the user about a "required" field.
        for language, table in mod.STRINGS.items():
            joined = " ".join(str(v) for v in table.values())
            self.assertNotIn("必填", joined)
            self.assertNotIn("必須", joined)
            self.assertNotIn("required", joined.lower())


class DefaultOutputDirTest(unittest.TestCase):
    def test_is_userprofile_videos_as_a_full_path(self):
        import os
        expected = os.path.join(os.environ.get("USERPROFILE") or os.path.expanduser("~"),
                                "Videos")
        self.assertEqual(mod.default_output_dir(), expected)
        self.assertTrue(os.path.isabs(mod.default_output_dir()))
        self.assertNotIn("%", mod.default_output_dir())

    def test_blank_entry_falls_back_to_the_default(self):
        self.assertEqual(mod.resolve_output_dir(""), mod.default_output_dir())
        self.assertEqual(mod.resolve_output_dir("   "), mod.default_output_dir())
        self.assertEqual(mod.resolve_output_dir(r"D:\elsewhere"), r"D:\elsewhere")


class DurationTest(unittest.TestCase):
    def test_ffmpeg_banner_duration(self):
        line = ("  Duration: 00:01:02.34, start: 0.000000, bitrate: 1234 kb/s")
        self.assertAlmostEqual(mod.parse_duration(line), 62.34, places=2)

    def test_not_available_is_none(self):
        self.assertIsNone(mod.parse_duration("  Duration: N/A, bitrate: N/A"))

    def test_progress_time(self):
        self.assertAlmostEqual(mod.parse_progress_time("frame= 10 time=00:00:12.50 bitrate=1"),
                               12.5, places=2)
        self.assertIsNone(mod.parse_progress_time("frame= 10"))


class EtaFormatTest(unittest.TestCase):
    def test_seconds_minutes_hours(self):
        self.assertEqual(mod.format_seconds(42), "42s")
        self.assertEqual(mod.format_seconds(200), "3m20s")
        self.assertEqual(mod.format_seconds(3780), "1h03m")

    def test_unknown(self):
        self.assertEqual(mod.format_seconds(None), "--")

    def test_negative_and_nan(self):
        self.assertEqual(mod.format_seconds(-5), "--")
        self.assertEqual(mod.format_seconds(float("nan")), "--")

    def test_size(self):
        self.assertEqual(mod.format_size(0), "0 MB")
        self.assertEqual(mod.format_size(600 * 1024), "600 KB")
        self.assertEqual(mod.format_size(6 * 1024 * 1024), "6.0 MB")
        self.assertEqual(mod.format_size(2 * 1024 ** 3), "2.00 GB")


class ProgressTrackerTest(unittest.TestCase):
    def test_total_set_by_the_duration_probe(self):
        # The encode runs at -loglevel error, so its banner is suppressed; the total
        # is filled in from the separate probe_duration() call.
        tracker = mod.ProgressTracker()
        tracker.total = 29.16
        self.assertIsNone(tracker.percent())
        pct, _ = tracker.feed("out_time_us=14580000")
        self.assertAlmostEqual(pct, 50.0, places=1)

    def test_duration_before_first_position_is_not_zero_percent(self):
        tracker = mod.ProgressTracker()
        tracker.total = 29.16
        self.assertIsNone(tracker.percent())

    def test_percent_tracks_out_time(self):
        tracker = mod.ProgressTracker()
        tracker.feed("  Duration: 00:00:20.00, start: 0.000000, bitrate: 1000 kb/s")
        self.assertIsNone(tracker.percent())
        pct, position = tracker.feed("out_time_us=5000000")
        self.assertAlmostEqual(position, 5.0, places=3)
        self.assertAlmostEqual(pct, 25.0, places=3)

    def test_end_key_marks_finished(self):
        tracker = mod.ProgressTracker()
        tracker.feed("Duration: 00:00:10.00, start: 0, bitrate: 1")
        tracker.feed("out_time_us=2000000")
        tracker.feed("progress=continue")
        self.assertFalse(tracker.finished)
        tracker.feed("progress=end")
        self.assertTrue(tracker.finished)
        self.assertAlmostEqual(tracker.percent(), 100.0, places=3)

    def test_percent_is_clamped(self):
        tracker = mod.ProgressTracker()
        tracker.feed("Duration: 00:00:10.00, start: 0, bitrate: 1")
        pct, _ = tracker.feed("out_time_us=90000000")
        self.assertEqual(pct, 100.0)

    def test_human_time_line_also_parsed(self):
        tracker = mod.ProgressTracker()
        tracker.feed("Duration: 00:01:00.00, start: 0, bitrate: 1")
        pct, _ = tracker.feed("frame=90 fps=30 time=00:00:30.00 bitrate=1000kbits/s")
        self.assertAlmostEqual(pct, 50.0, places=2)

    def test_na_does_not_erase_the_last_position(self):
        # Real libaom output has out_time_us=N/A between frames. Blanking the
        # percentage there made the row flicker between "21%" and "--".
        tracker = mod.ProgressTracker()
        tracker.total = 10.0
        pct, pos = tracker.feed("out_time_us=2000000")
        self.assertAlmostEqual(pct, 20.0, places=2)
        pct, pos = tracker.feed("out_time_us=N/A")
        self.assertAlmostEqual(pct, 20.0, places=2)
        self.assertAlmostEqual(pos, 2.0, places=2)

    def test_probe_duration_survives_a_missing_binary(self):
        self.assertIsNone(mod.probe_duration(r"C:\definitely\no\ffmpeg.exe", "x.mp4"))


class OutputNamingTest(unittest.TestCase):
    def test_plain_source_keeps_its_name(self):
        self.assertEqual(mod.default_output_name(r"D:\a\ep1.mkv"), "ep1.mp4")
        self.assertEqual(mod.default_output_name(r"D:\a\ep1.MOV"), "ep1.mp4")

    def test_mp4_source_never_overwrites_itself(self):
        self.assertEqual(mod.default_output_name(r"D:\a\ep1.mp4"), "ep1.av1.mp4")

    def test_mp4_source_the_classic_way(self):
        self.assertEqual(mod.default_output_name(r"D:\a\ep1.MP4"), "ep1.av1.mp4")

    def test_extension_is_replaced_not_appended(self):
        # The old code turned webm/mts/flv into "<name>.mp4" while holding the source
        # in the only encoder slot; the container change must stay explicit.
        self.assertEqual(mod.default_output_name("clip.webm"), "clip.mp4")
        self.assertEqual(mod.default_output_name("clip.m2ts"), "clip.mp4")

    def test_name_without_extension(self):
        self.assertEqual(mod.default_output_name("noext"), "noext.mp4")


class PlanOutputsTest(unittest.TestCase):
    def test_same_name_from_two_folders_gets_numbered(self):
        plan = mod.plan_outputs([r"C:\one\ep.mp4", r"D:\two\ep.mp4"], r"E:\out")
        self.assertEqual(plan[r"C:\one\ep.mp4"], os.path.join(r"E:\out", "ep.av1.mp4"))
        # Both sources are .mp4, so both avoid clobbering themselves; the second one
        # would collide with the first and must be numbered.
        self.assertEqual(plan[r"D:\two\ep.mp4"], os.path.join(r"E:\out", "ep.av1 (2).mp4"))

    def test_three_sources_with_gap_sizes(self):
        # A mkv source maps to ep.mp4, a webm source to ep.mp4 too; both are distinct
        # sources producing the same name and must not share a destination.
        plan = mod.plan_outputs([r"C:\a\ep.mkv", r"D:\b\ep.webm"], r"E:\out")
        names = sorted(os.path.basename(p) for p in plan.values())
        self.assertEqual(names, ["ep (2).mp4", "ep.mp4"])

    def test_missing_output_dir_falls_back_to_the_source_folder(self):
        plan = mod.plan_outputs([r"C:\a\ep.mkv"], "")
        self.assertEqual(plan[r"C:\a\ep.mkv"], os.path.join(r"C:\a", "ep.mp4"))

    def test_case_insensitive_collision(self):
        plan = mod.plan_outputs([r"C:\a\Ep.mkv", r"C:\b\eP.mkv"], r"E:\out")
        names = [os.path.basename(p) for p in plan.values()]
        self.assertEqual(len({n.lower() for n in names}), 2, names)

    def test_existing_file_in_the_output_folder_is_not_replaced(self):
        import shutil
        folder = tempfile.mkdtemp(prefix="av1plan_")
        try:
            touch(os.path.join(folder, "ep.mp4"))
            plan = mod.plan_outputs([r"C:\a\ep.mkv"], folder)
            self.assertEqual(os.path.basename(plan[r"C:\a\ep.mkv"]), "ep (2).mp4")
        finally:
            shutil.rmtree(folder, ignore_errors=True)


class UniqueOutputPathTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="av1out_")

    def tearDown(self):
        import shutil
        shutil.rmtree(self.dir, ignore_errors=True)

    def test_free_name_when_empty_folder(self):
        final, work = mod.unique_output_path(self.dir, "ep.mp4")
        self.assertEqual(final, os.path.join(self.dir, "ep.mp4"))
        self.assertTrue(work.endswith(mod.PART_SUFFIX))
        self.assertNotEqual(final, work)

    def test_existing_file_is_never_reused(self):
        touch(os.path.join(self.dir, "ep.mp4"))
        touch(os.path.join(self.dir, "ep (2).mp4"))
        final, work = mod.unique_output_path(self.dir, "ep.mp4")
        self.assertEqual(final, os.path.join(self.dir, "ep (3).mp4"))
        self.assertNotEqual(final.lower(), work.lower())

    def test_work_name_never_collides_with_final(self):
        for name in ("ep.mp4", "ep (2).mp4"):
            final, work = mod.unique_output_path(self.dir, name)
            self.assertFalse(os.path.normcase(final) == os.path.normcase(work))


class SettingsTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix="av1cfg_")
        self.path = os.path.join(self.dir, "cfg.json")

    def tearDown(self):
        import shutil
        shutil.rmtree(self.dir, ignore_errors=True)

    def test_round_trip(self):
        self.assertTrue(mod.save_settings({"output_dir": r"E:\out", "concurrency": 3},
                                          self.path))
        self.assertEqual(mod.load_settings(self.path),
                         {"output_dir": r"E:\out", "concurrency": 3})

    def test_missing_file_is_empty_settings(self):
        self.assertEqual(mod.load_settings(self.path), {})

    def test_corrupt_file_is_empty_settings(self):
        with open(self.path, "w", encoding="utf-8") as handle:
            handle.write("{not json")
        self.assertEqual(mod.load_settings(self.path), {})

    def test_non_object_json_is_ignored(self):
        with open(self.path, "w", encoding="utf-8") as handle:
            handle.write("[1, 2, 3]")
        self.assertEqual(mod.load_settings(self.path), {})

    def test_saved_path_must_still_exist(self):
        self.assertEqual(mod._saved_path({"output_dir": self.dir}, "output_dir"), self.dir)
        self.assertEqual(mod._saved_path({"output_dir": os.path.join(self.dir, "gone")},
                                         "output_dir"), "")
        self.assertEqual(mod._saved_path({"output_dir": "   "}, "output_dir"), "")

    def test_int_setting_is_clamped(self):
        self.assertEqual(mod._saved_int({"concurrency": 99}, "concurrency", 1, 1, 16), 16)
        self.assertEqual(mod._saved_int({"concurrency": 0}, "concurrency", 1, 1, 16), 1)
        self.assertEqual(mod._saved_int({"concurrency": "x"}, "concurrency", 1, 1, 16), 1)


class FfmpegCommandTest(unittest.TestCase):
    def test_arguments_have_progress_and_temp_target(self):
        cmd = mod.ffmpeg_command("ffmpeg.exe", r"C:\a\ep.mkv", ["-c:v", "av1_nvenc"],
                                 r"E:\out\ep.mp4.av1part")
        self.assertIn("-progress", cmd)
        self.assertEqual(cmd[cmd.index("-progress") + 1], "pipe:1")
        self.assertIn("-nostats", cmd)
        self.assertEqual(cmd[-1], r"E:\out\ep.mp4.av1part")
        self.assertEqual(cmd[cmd.index("-i") + 1], r"C:\a\ep.mkv")

    def test_container_is_forced_for_the_temp_extension(self):
        # Regression: .av1part is not a known extension, so ffmpeg refused to start
        # until -f mp4 was added ("Unable to choose an output format").
        cmd = mod.ffmpeg_command("ffmpeg.exe", "in.mkv", [], "out.mp4.av1part")
        self.assertIn("-f", cmd)
        self.assertEqual(cmd[cmd.index("-f") + 1], "mp4")
        self.assertLess(cmd.index("-f"), len(cmd) - 1)

    def test_never_writes_the_source_path(self):
        cmd = mod.ffmpeg_command("ffmpeg.exe", r"C:\a\ep.mp4", [], r"E:\out\ep.av1.mp4.av1part")
        # The source appears exactly once, as the -i input; the output side never
        # points at it, so a source can never be clobbered by its own encode.
        self.assertEqual(cmd.count(r"C:\a\ep.mp4"), 1)
        self.assertEqual(cmd[cmd.index("-i") + 1], r"C:\a\ep.mp4")
        self.assertNotEqual(cmd[-1], r"C:\a\ep.mp4")


class QualityPresetTest(unittest.TestCase):
    # The single pre-1.0.2 setting. Medium must stay byte-for-byte identical.
    ORIGINAL = {
        "nvidia": ["-preset", "p7", "-rc", "vbr", "-cq", "28", "-b:v", "0", "-tune", "hq"],
        "amd": ["-quality", "quality", "-rc", "cqp", "-qp_i", "28", "-qp_p", "28"],
        "intel": ["-preset", "7", "-global_quality", "28"],
        "cpu": ["-preset", "6", "-crf", "30"],
        "cpu_aom": ["-cpu-used", "6", "-crf", "30"],
    }
    TIERS = {
        "nvidia": {
            "high": ["-preset", "p7", "-rc", "vbr", "-cq", "22", "-b:v", "0", "-tune", "hq"],
            "low": ["-preset", "p7", "-rc", "vbr", "-cq", "34", "-b:v", "0", "-tune", "hq"],
        },
        "amd": {
            "high": ["-quality", "quality", "-rc", "cqp", "-qp_i", "22", "-qp_p", "22"],
            "low": ["-quality", "quality", "-rc", "cqp", "-qp_i", "34", "-qp_p", "34"],
        },
        "intel": {
            "high": ["-preset", "7", "-global_quality", "22"],
            "low": ["-preset", "7", "-global_quality", "34"],
        },
        "cpu": {
            "high": ["-preset", "6", "-crf", "24"],
            "low": ["-preset", "6", "-crf", "36"],
        },
        "cpu_aom": {
            "high": ["-cpu-used", "6", "-crf", "24"],
            "low": ["-cpu-used", "6", "-crf", "36"],
        },
    }

    def test_medium_is_the_old_setting_unchanged(self):
        for key, args in self.ORIGINAL.items():
            backend = mod.BACKENDS_BY_KEY[key]
            self.assertEqual(backend["args"], args)
            full = mod.build_ffmpeg_args(key)
            self.assertEqual(full, ["-c:v", backend["codec"], *args, *mod.COMMON_ARGS])
            self.assertNotIn("-vf", full)

    def test_high_and_low_arguments_per_backend(self):
        for key, tiers in self.TIERS.items():
            backend = mod.BACKENDS_BY_KEY[key]
            for quality, args in tiers.items():
                with self.subTest(backend=key, quality=quality):
                    self.assertEqual(mod.quality_args(backend, quality), args)
                    self.assertEqual(mod.build_ffmpeg_args(key, quality),
                                     ["-c:v", backend["codec"], *args, *mod.COMMON_ARGS])

    def test_speed_preset_and_rate_control_stay_the_same_across_tiers(self):
        # Only the quality knob moves; the rate-control mode and speed preset do not.
        knobs = ("-cq", "-qp_i", "-qp_p", "-global_quality", "-crf")
        for key, backend in mod.BACKENDS_BY_KEY.items():
            medium = mod.quality_args(backend, "medium")
            for quality in ("high", "low"):
                args = mod.quality_args(backend, quality)
                self.assertEqual(len(args), len(medium))
                diffs = [(a, b) for a, b in zip(medium, args) if a != b]
                self.assertTrue(diffs, "%s/%s changed nothing" % (key, quality))
                for before, after in diffs:
                    self.assertIn(medium[medium.index(before) - 1], knobs)
                    self.assertNotEqual(before, after)
                    # Lower value = higher quality; the position is diff index in args.
                for i, arg in enumerate(args):
                    if i > 0 and args[i - 1] in knobs:
                        m = int(medium[i])
                        v = int(arg)
                        self.assertEqual(v < m, quality == "high", (key, quality, args[i - 1], v, m))
                        self.assertEqual(abs(v - m), 6, (key, quality, args[i - 1], v, m))

    def test_default_tier_is_medium_and_order_is_high_medium_low(self):
        self.assertEqual(mod.DEFAULT_QUALITY, "medium")
        self.assertEqual([p["key"] for p in mod.QUALITY_PRESETS], ["high", "medium", "low"])

    def test_unknown_quality_falls_back_to_medium(self):
        for key in mod.BACKENDS_BY_KEY:
            self.assertEqual(mod.build_ffmpeg_args(key, "ultra"), mod.build_ffmpeg_args(key, "medium"))
            self.assertEqual(mod.build_ffmpeg_args(key, None), mod.build_ffmpeg_args(key, "medium"))


class ResolutionPresetTest(unittest.TestCase):
    def test_default_and_order(self):
        self.assertEqual(mod.DEFAULT_RESOLUTION, "source")
        self.assertEqual([(p["key"], p["size"]) for p in mod.RESOLUTION_PRESETS],
                         [("source", None), ("2160p", (3840, 2160)),
                          ("1080p", (1920, 1080)), ("720p", (1280, 720))])

    def test_source_keeps_the_exact_old_arguments(self):
        self.assertIsNone(mod.scale_filter("source"))
        self.assertEqual(mod.build_ffmpeg_args("cpu_aom", "high", "source"),
                         ["-c:v", "libaom-av1", "-cpu-used", "6", "-crf", "24", *mod.COMMON_ARGS])

    def test_filter_caps_at_target_never_upscales_and_keeps_aspect(self):
        # min(target, source) caps the box; fit inside preserving AR; even dimensions.
        for key, (w, h) in (("2160p", (3840, 2160)), ("1080p", (1920, 1080)),
                            ("720p", (1280, 720))):
            expected = ("scale=w='min(%d,iw)':h='min(%d,ih)':"
                        "force_original_aspect_ratio=decrease:force_divisible_by=2:"
                        "flags=lanczos" % (w, h))
            self.assertEqual(mod.scale_filter(key), expected)

    def test_quality_and_resolution_combine(self):
        full = mod.build_ffmpeg_args("nvidia", "low", "1080p")
        self.assertEqual(full, [
            "-c:v", "av1_nvenc", "-preset", "p7", "-rc", "vbr", "-cq", "34",
            "-b:v", "0", "-tune", "hq", "-vf", mod.scale_filter("1080p"),
            *mod.COMMON_ARGS,
        ])
        self.assertEqual(full.count("-vf"), 1)
        self.assertEqual(full[-len(mod.COMMON_ARGS):], mod.COMMON_ARGS)

    def test_unknown_resolution_falls_back_to_source(self):
        for key in ("8k", "", None, "SOURCE"):
            self.assertIsNone(mod.scale_filter(key))
            self.assertEqual(mod.build_ffmpeg_args("amd", "high", key),
                             mod.build_ffmpeg_args("amd", "high", "source"))


class PresetSettingsTest(unittest.TestCase):
    def test_missing_old_settings_get_defaults(self):
        old = {"output_dir": r"C:\Videos", "concurrency": 1, "encoder": "cpu"}
        self.assertEqual(mod._saved_choice(old, "quality", mod.QUALITY_BY_KEY, mod.DEFAULT_QUALITY),
                         "medium")
        self.assertEqual(mod._saved_choice(old, "resolution", mod.RESOLUTION_BY_KEY,
                                           mod.DEFAULT_RESOLUTION), "source")

    def test_saved_choices_survive(self):
        saved = {"quality": "low", "resolution": "720p"}
        self.assertEqual(mod._saved_choice(saved, "quality", mod.QUALITY_BY_KEY, mod.DEFAULT_QUALITY),
                         "low")
        self.assertEqual(mod._saved_choice(saved, "resolution", mod.RESOLUTION_BY_KEY,
                                           mod.DEFAULT_RESOLUTION), "720p")

    def test_junk_values_fall_back(self):
        for junk in ("ultra", "", None, 3, ["low"], {"key": "low"}):
            saved = {"quality": junk, "resolution": junk}
            self.assertEqual(mod._saved_choice(saved, "quality", mod.QUALITY_BY_KEY,
                                               mod.DEFAULT_QUALITY), "medium")
            self.assertEqual(mod._saved_choice(saved, "resolution", mod.RESOLUTION_BY_KEY,
                                               mod.DEFAULT_RESOLUTION), "source")

    def test_every_dropdown_label_exists_in_every_language(self):
        for table in mod.STRINGS.values():
            for preset in (*mod.QUALITY_PRESETS, *mod.RESOLUTION_PRESETS):
                self.assertIn(preset["label_key"], table)
            for key in ("resolution", "quality", "tip_resolution", "tip_quality",
                        "log_quality_switched", "log_resolution_switched", "log_resolution",
                        "log_resolution_source", "log_resolution_target"):
                self.assertIn(key, table)


if __name__ == "__main__":
    unittest.main(verbosity=2)
