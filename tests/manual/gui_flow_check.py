"""Drive the real GUI object headless: no window on screen, no real ffmpeg run.

The GUI is created with root.withdraw(), so nothing appears and the pointer is
never touched. The conversion worker is the real one; only FFMPEG is replaced by a
fake that prints the same progress lines ffmpeg does, so the pass path, the output
naming, the per-row percentages and the stats row are all exercised for real.
"""
import io
import ctypes
import os
import sys as _sys

_sys.stdout = io.TextIOWrapper(_sys.stdout.buffer, encoding="utf-8", errors="replace")
_sys.stderr = io.TextIOWrapper(_sys.stderr.buffer, encoding="utf-8", errors="replace")
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
TMP = os.path.join(ROOT, "tmp")
sys.path.insert(0, os.path.join(ROOT, "tests"))
import test_core  # noqa: E402  (loads the module under test)

mod = test_core.mod
mod.settings_path = lambda: os.path.join(tempfile.gettempdir(),
                                         "av1_gui_flow_check_settings.json")
try:
    os.remove(mod.settings_path())
except OSError:
    pass

FAKE = os.path.join(tempfile.mkdtemp(prefix="fakeff_"), "fake_ffmpeg.pyw")
FAKE_SOURCE = "\n".join([
    "import sys, time",
    "out = sys.argv[-1]",
    "if not sys.argv[-1].endswith('.av1part'):",
    "    out = sys.argv[-2]",
    "sys.stderr.write('Input #0, mov,mp4, from source:' + chr(10))",
    "sys.stderr.write('  Duration: 00:00:10.00, start: 0.000000, bitrate: 1000 kb/s' + chr(10))",
    "sys.stderr.flush()",
    "with open(out, 'wb') as fh:",
    "    fh.write(b'encoded')",
    "for step in range(1, 6):",
    "    sys.stdout.write('out_time_us=%d' % (step * 2000000) + chr(10))",
    "    sys.stdout.write('progress=continue' + chr(10))",
    "    sys.stdout.flush()",
    "    time.sleep(0.15)",
    "sys.stdout.write('progress=end' + chr(10))",
    "sys.stdout.flush()",
    "",
])
with open(FAKE, "w", encoding="utf-8") as handle:
    handle.write(FAKE_SOURCE)


def fake_ffmpeg(ffmpeg, source, args, work_path):
    """Stand-in for ffmpeg_command: same shape, runs the fake encoder instead."""
    return [sys.executable, FAKE, source, work_path]

failures = []


def check(label, condition, detail=""):
    print(("  ok   " if condition else "  FAIL ") + label + ("  " + str(detail) if detail else ""))
    if not condition:
        failures.append(label)


os.makedirs(TMP, exist_ok=True)
work = tempfile.mkdtemp(prefix="av1_gui_", dir=TMP)
out_dir = os.path.join(work, "输出 目录")
os.makedirs(out_dir)
src_dir = os.path.join(work, "sources")
os.makedirs(src_dir)
sources = []
for name in ("第一话.mp4", "第二话.mkv"):
    path = os.path.join(src_dir, name)
    with open(path, "wb") as handle:
        handle.write(b"x" * 2048)
    sources.append(path)

client = mod.TkinterDnD.Tk()
client.withdraw()
client.report_callback_exception = lambda *a: print("TCL CALLBACK ERROR", a)
app = mod.ConverterGUI(client)
mod.FFMPEG_CMD = sys.executable
mod.ffmpeg_command = fake_ffmpeg
mod.probe_duration = lambda ffmpeg, source: 10.0   # the fake encoder never prints a banner
client.update()

# A messagebox would block a headless run; record the calls instead.
shown = []
mod.messagebox.showinfo = lambda *a, **k: shown.append(("info", a))
mod.messagebox.showwarning = lambda *a, **k: shown.append(("warn", a))
mod.messagebox.showerror = lambda *a, **k: shown.append(("error", a))

print("\n1. the output folder starts at the default")
check("output folder prefilled", app.output_var.get() == mod.default_output_dir(),
      app.output_var.get())
check("default is the full USERPROFILE\\Videos path",
      app.output_var.get().lower().endswith("videos")
      and "%" not in app.output_var.get() and os.path.isabs(app.output_var.get()),
      app.output_var.get())
check("the entry shows that path", app.output_entry.get() == app.output_var.get(),
      app.output_entry.get())

print("\n2. a folder that cannot be written is refused")
blocker = os.path.join(work, "blocker.txt")
with open(blocker, "w") as handle:
    handle.write("x")
app._add_paths(sources)
app.output_var.set(os.path.join(blocker, "sub"))  # a path under a FILE cannot be a folder
shown.clear()
app._start()
check("unwritable output folder is reported",
      any(kind == "error" for kind, _ in shown), shown[-1:])
check("no worker was started for a bad folder", not (app.worker and app.worker.is_alive()))

print("\n3. a real run writes into the chosen folder")
app.output_var.set(out_dir)
client.update()
check("window title is the plain app name", client.title() == mod.APP_TITLE, client.title())
shown.clear()
app._start()


def wait_for_batch(window, application, timeout=60):
    """A real mainloop is what the app runs under; worker root.after needs it."""
    t0 = time.time()

    def poll():
        if not application._busy and application.worker is not None \
                and not application.worker.is_alive():
            window.quit()
        elif time.time() - t0 > timeout:
            print("   TIMEOUT waiting for the batch")
            window.quit()
        else:
            window.after(100, poll)

    window.after(50, poll)
    window.mainloop()


wait_for_batch(client, app)
client.update()

produced = sorted(os.listdir(out_dir))
print("   output dir contains:", produced)
check("both outputs exist", len(produced) == 2, produced)
check("mp4 source does not overwrite itself", "第一话.av1.mp4" in produced, produced)
check("mkv source keeps its name", "第二话.mp4" in produced, produced)
check("no .av1part left behind", not any(p.endswith(mod.PART_SUFFIX) for p in produced))
check("sources are untouched", all(os.path.isfile(p) and os.path.getsize(p) == 2048
                                   for p in sources))
statuses = [app._row_state.get(p, {}).get("status") for p in sources]
check("every row is marked done", statuses == ["done", "done"], statuses)
check("rows show a done mark", all("[ok]" in row for row in app.listbox.get(0, "end")),
      app.listbox.get(0, "end"))
check("progress bar reached the end", float(app.progress["value"]) == 2.0,
      app.progress["value"])
check("done dialog shown", any(kind == "info" for kind, _ in shown), shown[-1:])
print("   stats row:", app.list_stats_var.get())
check("stats row counts the files", "2" in app.list_stats_var.get(), app.list_stats_var.get())
check("stats row names the output folder", out_dir in app.list_stats_var.get())

print("\n4. the progress callback really reports a percentage")
seen = []
queued = []
app._ui_call = lambda func: queued.append(func)   # we are not inside mainloop here
app._update_running_row = lambda source, pct: seen.append((os.path.basename(source), pct))
ok, message = app._convert_one(sources[0], os.path.join(out_dir, "probe.mp4"),
                               "nvidia", lambda *a: None)
for call in queued:
    call()
check("fake encode succeeded", ok, message)
check("no part file left after success",
      not os.path.exists(os.path.join(out_dir, "probe.mp4" + mod.PART_SUFFIX)))
percentages = [pct for _name, pct in seen if pct is not None]
check("percentages were reported while encoding", percentages == [20, 40, 60, 80, 100],
      percentages)

print("\n5. Stop cancels a running encode without leaving a part file")
client2 = mod.TkinterDnD.Tk()
client2.withdraw()
app2 = mod.ConverterGUI(client2)
app2._active_backend_key = "nvidia"
app2._active_output_dir = out_dir
app2._active_concurrency = 1
app2.output_var.set(out_dir)
app2._add_paths([sources[0]])
app2._plan = mod.plan_outputs([sources[0]], out_dir)
slow_target = app2._plan[sources[0]]
slow_work = mod.unique_work_path(slow_target)
slow = subprocess.Popen([sys.executable, "-c",
                         "import time; open(r'%s','wb').write(b'partial'); time.sleep(30)"
                         % slow_work.replace("'", "\\'")],
                        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
time.sleep(1.0)
with app2._process_lock:
    app2._processes[sources[0]] = (slow, slow_work)
app2.stop_event.set()
app2._kill_running_processes()
slow.wait(timeout=10)
check("stop killed the encoder children", slow.poll() is not None, slow.poll())
for _ in range(50):
    if not os.path.exists(slow_work):
        break
    time.sleep(0.1)
check("stop removed the part file", not os.path.exists(slow_work), slow_work)

print("\n6. list interactions")
app2._set_ui_busy(False)   # the Stop test above left the UI in its busy state
listbox = app2.listbox
listbox.selection_clear(0, "end")
listbox.selection_set(0)
app2._on_list_selection()
check("Remove is enabled with a selection", str(app2.remove_btn["state"]) == "normal",
      app2.remove_btn["state"])
app2._on_delete_key()
check("Delete removed the selected row", len(app2.file_list) == 0, app2.file_list)
app2._add_paths(sources)
listbox.selection_clear(0, "end")
listbox.activate(0)
app2._remove_selected()
check("Remove Selected works with only the focus, no selection",
      len(app2.file_list) == 1, app2.file_list)

print("\n7. duplicates are not added twice")
app2._add_paths([sources[0], sources[0], os.path.normpath(sources[0])])
check("the same file is listed once", app2.file_list.count(os.path.normpath(sources[0])) == 1,
      app2.file_list)

print("\n8. drop parsing survives spaces and braces")
class Drop:  # minimal stand-in for the Tk DnD event
    pass


event = Drop()
event.data = "{C:/dir with space/a b.mp4} C:/plain.mp4"
tokenized = list(app2.root.tk.splitlist(event.data))
check("braced path with a space stays whole", tokenized[0] == "C:/dir with space/a b.mp4",
      tokenized)

print("\n9. settings round-trip through the real save path")
config = os.path.join(work, "cfg.json")
mod.settings_path = lambda: config
app2.output_var.set(out_dir)
app2.concurrent_var.set(4)
app2._save_settings()
saved = mod.load_settings(config)
check("output folder persisted", saved.get("output_dir") == out_dir, saved)
check("concurrency persisted", saved.get("concurrency") == 4, saved)

print("\n10. a configured app reopens with the folder already filled in")
client3 = mod.TkinterDnD.Tk()
client3.withdraw()
app3 = mod.ConverterGUI(client3)
check("folder restored", app3.output_var.get() == out_dir, app3.output_var.get())
check("plain title", client3.title() == mod.APP_TITLE, client3.title())

print("\n11. an emptied folder falls back to the default instead of blocking")
app3.output_var.set("")
shown.clear()
app3._add_paths(["D:/not-a-real-file.mp4"])   # one row so the flow reaches the folder logic
app3.file_list = ["D:/not-a-real-file.mp4"]
app3._start()
kinds = [kind for kind, _ in shown]
check("no 'required' warning popped", not any(
    a and len(a) > 1 and "输出目录" in str(a[0]) for a in (x[1] for x in shown)), shown)

for window in (app, app2, app3):
    try:
        window.root.destroy()
    except Exception:
        pass
shutil.rmtree(work, ignore_errors=True)
shutil.rmtree(os.path.dirname(FAKE), ignore_errors=True)

print("\n" + "=" * 60)
if failures:
    print("RESULT: %d FAILURE(S)" % len(failures))
    for name in failures:
        print("  -", name)
    sys.exit(1)
print("RESULT: ALL GUI CHECKS PASSED")
