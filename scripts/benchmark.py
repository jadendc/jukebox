#!/usr/bin/env python3
"""Measures memory and CPU over a minute each of Jukebox, Rex alone and the Spotify app. Windows only.

    python scripts/benchmark.py
    python scripts/benchmark.py --only rex
    python scripts/benchmark.py --compare bench-results/earlier.json
    python scripts/benchmark.py --only jukebox --scenario paused --seconds 300
    python scripts/benchmark.py --only jukebox --scenario lyrics --pictures off

Scenarios other than `active` set Jukebox up, then leave it alone and measure only what follows:
`lyrics` with them open, `paused` with the song stopped, `open` with it playing on Home.

WARNING: it closes Rex, Soloist and Spotify completely, and every Rex session with them, so anything
running in Rex is lost. Run it from a terminal outside Rex.

A page with a timer opens in your browser: put it on another screen. Each app is closed and started
again, then the page counts down from 1:10. In the first ten seconds click the app's window and let
go. Jukebox then runs by itself, and Rex alone sits idle with one empty terminal: don't touch the
computer until the page says so. What Jukebox adds to a Rex that is already in use is the first less
the second. In the Spotify app
this script can't press anything, so you click what the page says, when it says it.
"""

import argparse
import atexit
import ctypes as C
import ctypes.wintypes as W
import hashlib
import http.server
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
import webbrowser

FLAVOR = "dev.rexkit.jukebox.player"
NAMES = {"soloist.exe": "soloist", "rex.exe": "rex", "rexapp.exe": "rex", "rexkit.exe": "helper",
         "spotify.exe": "spotify"}
PARTS = {"jukebox": ("jukebox", "soloist", "helper", "rex"), "rex": ("rex",), "spotify": ("spotify",)}
WINDOWS = {"jukebox": "rexapp.exe", "rex": "rexapp.exe", "spotify": "spotify.exe"}
TITLES = {"jukebox": "Jukebox", "rex": "Rex alone", "spotify": "Spotify app"}
SECONDS, COUNTDOWN = 60, 10

# The second, the step, and what to do in the Spotify app. Both start on Home.
SESSION = [
    (2, "open", "Click Liked Songs, on the left"),
    (8, "shuffle", "Turn shuffle on (green). Leave it if it already is"),
    (12, "play", "Click the big play button"),
    (22, "lyrics", "Open the lyrics (microphone button)"),
    (34, "close", "Close the lyrics"),
    (40, "pause", "Pause"),
    (45, "resume", "Play again"),
    (50, "skip", "Skip once"),
]
# What sets each quiet scenario up. Measuring starts SETTLE after its first second.
SCENARIOS = {"active": SESSION, "open": SESSION[:3], "lyrics": SESSION[:4],
             "paused": SESSION[:3] + [(22, "pause", "Pause")]}
SETTLE = 30

PAGE = b"""<!doctype html>
<meta charset="utf-8">
<title>Jukebox benchmark</title>
<style>
 body{margin:0;min-height:100vh;display:grid;place-items:center;background:#111;color:#eee;
      font:18px system-ui,sans-serif;text-align:center}
 main{width:min(34rem,90vw)}
 #time{font-size:clamp(5rem,22vw,10rem);font-variant-numeric:tabular-nums;line-height:1}
 #state{letter-spacing:.1em;text-transform:uppercase;color:#1ed760}
 progress{width:100%;height:10px;accent-color:#1ed760}
 #next{color:#999}
 table{margin:1.5rem auto;border-collapse:collapse}
 td,th{padding:.3rem .8rem;border-bottom:1px solid #333;text-align:right}
 .bad #state{color:#ff6b6b}
</style>
<main><div id="state">starting</div><div id="time">1:10</div><progress id="bar" max="70" value="0"></progress>
<p id="now"></p><p id="next"></p><table id="result"></table></main>
<script>
const $ = id => document.getElementById(id);
const clock = s => Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0");
async function tick() {
  let s;
  try { s = await (await fetch("/state", {cache: "no-store"})).json(); } catch { return; }
  const left = Math.max(0, Math.ceil(s.seconds - s.elapsed));
  document.body.className = s.bad ? "bad" : "";
  $("state").textContent = s.state;
  $("time").textContent = clock(left);
  $("bar").value = s.elapsed;
  $("now").textContent = s.now;
  $("next").textContent = s.next;
  document.title = clock(left) + " - " + s.state;
  if (s.rows && !$("result").rows.length)
    for (const [i, row] of s.rows.entries()) {
      const tr = $("result").insertRow();
      for (const cell of row) tr.appendChild(document.createElement(i ? "td" : "th")).textContent = cell;
    }
}
setInterval(tick, 250);
</script>
"""

STATE = {"state": "getting ready", "now": "Keep your hands off until the timer ends.", "next": "",
         "length": SECONDS + COUNTDOWN, "start": None, "end": None, "bad": False, "rows": None}


def show(**changes):
    STATE.update(changes)


class Timer(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/state":
            start, end = STATE["start"], STATE["end"]
            elapsed = 0 if start is None else min(STATE["length"], (end or time.perf_counter()) - start)
            body = json.dumps({**STATE, "elapsed": elapsed, "seconds": STATE["length"]}).encode()
            kind = "application/json"
        else:
            body, kind = PAGE, "text/html; charset=utf-8"
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def open_timer():
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Timer)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    address = f"http://127.0.0.1:{server.server_port}/"
    say("timer page:", address)
    webbrowser.open_new(address)


class PROCESSENTRY(C.Structure):
    _fields_ = [("size", W.DWORD), ("use", W.DWORD), ("pid", W.DWORD), ("heap", C.c_size_t),
                ("module", W.DWORD), ("threads", W.DWORD), ("parent", W.DWORD), ("pri", W.LONG),
                ("flags", W.DWORD), ("exe", W.WCHAR * 260)]


class MEMORY(C.Structure):  # PROCESS_MEMORY_COUNTERS_EX2
    _fields_ = [("cb", W.DWORD), ("faults", W.DWORD)] + [(n, C.c_size_t) for n in (
        "peak_ws", "ws", "qpp", "qp", "qpnp", "qnp", "pagefile", "peak_pagefile", "commit",
        "private_ws")] + [("shared_commit", C.c_ulonglong)]


class LASTINPUT(C.Structure):
    _fields_ = [("cb", W.UINT), ("time", W.DWORD)]


def windows():
    k, u = C.WinDLL("kernel32", use_last_error=True), C.WinDLL("user32")
    for name in ("CreateToolhelp32Snapshot", "OpenProcess", "GetCurrentProcess"):
        getattr(k, name).restype = W.HANDLE
    k.Process32FirstW.argtypes = k.Process32NextW.argtypes = [W.HANDLE, C.POINTER(PROCESSENTRY)]
    k.CloseHandle.argtypes = [W.HANDLE]
    k.K32GetProcessMemoryInfo.argtypes = [W.HANDLE, C.POINTER(MEMORY), W.DWORD]
    k.QueryProcessCycleTime.argtypes = [W.HANDLE, C.POINTER(C.c_ulonglong)]
    k.QueryFullProcessImageNameW.argtypes = [W.HANDLE, W.DWORD, W.LPWSTR, C.POINTER(W.DWORD)]
    k.GetTickCount.restype = W.DWORD
    u.GetForegroundWindow.restype = W.HWND
    u.GetWindowThreadProcessId.argtypes = [W.HWND, C.POINTER(W.DWORD)]
    u.EnumWindows.argtypes = [C.c_void_p, W.LPARAM]
    for name in ("IsWindowVisible", "SetForegroundWindow", "GetWindowTextLengthW"):
        getattr(u, name).argtypes = [W.HWND]
    u.ShowWindow.argtypes = [W.HWND, C.c_int]
    return k, u


def processes():
    snapshot = kernel.CreateToolhelp32Snapshot(2, 0)
    entry = PROCESSENTRY()
    entry.size = C.sizeof(entry)
    found = []
    more = kernel.Process32FirstW(snapshot, C.byref(entry))
    while more:
        found.append((entry.pid, entry.parent, entry.exe.lower()))
        more = kernel.Process32NextW(snapshot, C.byref(entry))
    kernel.CloseHandle(snapshot)
    return found


def ours():
    """Rex, Soloist, Jukebox and Spotify, as (pid, name)."""
    return [(pid, name) for pid, _, name in processes()
            if name in NAMES or name.startswith("rexkit-jukebox")]


def cycles(handle):
    count = C.c_ulonglong()
    kernel.QueryProcessCycleTime(handle, C.byref(count))
    return count.value


class UNICODE_STRING(C.Structure):
    _fields_ = [("length", W.USHORT), ("maximum", W.USHORT), ("buffer", C.c_void_p)]


def command_line(handle):
    """What a process was started with, or nothing where Windows won't say."""
    buffer, size = C.create_string_buffer(65536), W.ULONG()
    # 60: ProcessCommandLineInformation.
    if ntdll.NtQueryInformationProcess(handle, 60, buffer, len(buffer), C.byref(size)):
        return ""
    text = UNICODE_STRING.from_buffer(buffer)
    return C.wstring_at(text.buffer, text.length // 2) if text.buffer else ""


def role(name, line):
    """What kind of run a process is. Only command words are kept, never what follows them."""
    rest = line.split('"', 2)[-1] if line.startswith('"') else line.partition(" ")[2]
    # It ended before it could be asked.
    if not line:
        return f"{name.rsplit('.', 1)[0]} (unknown)"
    # Rex starts the pane with this where it shows pictures.
    words = [word for word in rest.split() if word != "--pictures"]
    if name.startswith("rexkit-jukebox"):
        taken = words[:2] if words[:1] == ["--soloist"] else words[:1]
        return " ".join(["jukebox", *(taken or ["pane"])])
    if name == "soloist.exe":
        if "--type=" in rest:
            return "soloist helper"
        return " ".join(["soloist", *words[words.index("ctl"):][:2]]) if "ctl" in words else "soloist"
    if name in ("rex.exe", "rexkit.exe") and words and words[0].replace("-", "").isalpha():
        return f"{name[:-4]} {words[0]}"
    return name.rsplit(".", 1)[0]


def cycles_per_second():
    """Cycles in a second of one busy core, to turn counted cycles into a share of a core."""
    me = kernel.GetCurrentThread()
    count = C.c_ulonglong()

    def now():
        kernel.QueryThreadCycleTime(me, C.byref(count))
        return count.value

    first, start = now(), time.perf_counter()
    while time.perf_counter() - start < 1:
        pass
    return (now() - first) / (time.perf_counter() - start)


def last_input():
    info = LASTINPUT()
    info.cb = C.sizeof(info)
    user.GetLastInputInfo(C.byref(info))
    return info.time


def idle_seconds():
    return ((kernel.GetTickCount() - last_input()) & 0xFFFFFFFF) / 1000


def owner(window):
    pid = W.DWORD()
    user.GetWindowThreadProcessId(window, C.byref(pid))
    return pid.value


def front():
    pid = owner(user.GetForegroundWindow())
    return next((name for p, _, name in processes() if p == pid), "")


def say(*words):
    print(time.strftime("%H:%M:%S"), *words, flush=True)


def rex(*args):
    done = subprocess.run(["rex", *args], capture_output=True, encoding="utf-8", errors="replace")
    return done.returncode, done.stdout


def blocks():
    """Each block in Rex as (id, flavor)."""
    code, text = rex("block", "list")
    lines = text.splitlines()[1:] if code == 0 else []
    return [(w[1], w[2]) for line in lines if len(w := line.split()) > 2]


def capture(block):
    return rex("capture", "-b", block, "--trim")[1]


def shown(block):
    """The pane's words above the player bar, without pictures and clocks, to see a change."""
    return re.sub(r"[^A-Za-z]+", " ", "\n".join(capture(block).rstrip().splitlines()[:-6]))


def setting(name):
    path = os.path.join(os.environ["APPDATA"], "rexkit-jukebox", "settings.json")
    try:
        with open(path, encoding="utf-8") as file:
            return json.load(file).get(name)
    except (OSError, ValueError):
        return None


def playback():
    """What Jukebox knows of the player: whether it plays, the song, shuffle."""
    path = os.path.join(os.environ["APPDATA"], "rexkit-jukebox", "report.json")
    try:
        with open(path, encoding="utf-8") as file:
            return json.load(file)["playback"] or {}
    except (OSError, ValueError, KeyError):
        return {}


def inside_rex():
    """Whether this script runs in a Rex block, where restarting Rex would end it."""
    parents = {pid: (parent, name) for pid, parent, name in processes()}
    pid, seen = os.getpid(), set()
    while pid in parents and pid not in seen:
        seen.add(pid)
        pid = parents[pid][0]
        if parents.get(pid, (0, ""))[1] == "rex.exe":
            return True
    return False


def program_path(name, *usual):
    """The file of a running program, or else the first of the usual places that has it."""
    for pid, one in ours():
        if one == name and (handle := kernel.OpenProcess(0x1000, False, pid)):
            path, size = C.create_unicode_buffer(1024), W.DWORD(1024)
            found = kernel.QueryFullProcessImageNameW(handle, 0, path, C.byref(size))
            kernel.CloseHandle(handle)
            if found:
                return path.value
    return next((path for path in map(os.path.expandvars, usual) if os.path.exists(path)), None)


def window_of(name):
    pids = {pid for pid, one in ours() if one == name}
    found = []

    @C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def look(window, _):
        if user.IsWindowVisible(window) and user.GetWindowTextLengthW(window) and owner(window) in pids:
            found.append(window)
        return True

    user.EnumWindows(look, 0)
    return found[0] if found else None


def close_everything():
    """Ends Rex with its sessions, Soloist, Jukebox and Spotify."""
    say("closing Rex, Soloist, Jukebox and Spotify")
    code, text = rex("ls")
    for line in text.splitlines()[1:] if code == 0 else []:
        if words := line.split():
            rex("kill", words[-1])
    rex("server", "stop")
    time.sleep(3)
    for pid, _ in ours():
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
    time.sleep(3)
    if ours():
        sys.exit(f"could not close: {sorted({name for _, name in ours()})}")


def start_jukebox(program):
    """Starts Rex with Jukebox as its only block."""
    say("starting Rex")
    os.startfile(program)
    time.sleep(10)
    rex("config", "reload")  # so that Rex asks Jukebox to register again
    time.sleep(8)
    if not blocks():
        rex("new")
        time.sleep(4)
    old = [block for block, _ in blocks()]
    if not old:
        sys.exit("Rex started without a session")
    rex("block", "new", FLAVOR, "-b", old[0], "--split", "right")
    time.sleep(8)
    for block in old:
        rex("block", "close", block)
    time.sleep(5)
    left = blocks()
    if [flavor for _, flavor in left] != [FLAVOR] or "unavailable" in capture(left[0][0]):
        sys.exit(f"Jukebox did not come up alone: {[flavor for _, flavor in left]}")
    return left[0][0]


def start_rex(program):
    """Starts Rex with one empty terminal, to say what Rex takes without Jukebox's pane."""
    say("starting Rex")
    os.startfile(program)
    time.sleep(10)
    if not blocks():
        rex("new")
        time.sleep(8)
    flavors = [flavor for _, flavor in blocks()]
    if len(flavors) != 1 or flavors[0] == FLAVOR:
        sys.exit(f"Rex did not come up with one terminal: {flavors}")
    time.sleep(15)


def start_spotify(program):
    say("starting the Spotify app")
    # Not the "spotify:" link: another player can have taken it over.
    os.startfile(program)
    for _ in range(30):
        time.sleep(1)
        if window_of("spotify.exe"):
            break
    else:
        sys.exit("the Spotify app did not open")
    time.sleep(15)


def countdown(app):
    """Ten seconds for the user to click the app and let go. Returns the time of zero."""
    start = time.perf_counter()
    show(state=f"{TITLES[app]}: get ready", start=start, end=None,
         now=f"Click the {'Spotify' if app == 'spotify' else 'Rex'} window, then let go.",
         next="Be on Home." if app == "spotify" else "Hands off when this reaches 1:00.")
    say(f"{TITLES[app]}: click its window now, ten seconds")
    if app != "spotify" and (window := window_of(WINDOWS[app])):
        user.ShowWindow(window, 3)  # maximized
        user.SetForegroundWindow(window)
    while time.perf_counter() - start < COUNTDOWN:
        time.sleep(0.1)
    if window := window_of(WINDOWS[app]):
        user.ShowWindow(window, 3)
    return start


def press(block, *keys):
    return rex("send-key", "-b", block, *keys)[0] == 0


def go_home(block):
    """Shows Home. Play, pause and skip do nothing inside a list, such as Liked Songs."""
    press(block, "shift+h")  # a plain "H" arrives as "h", which is history
    time.sleep(1)
    return "Jump back in" in capture(block)


def do(block, step):
    """Does one step in Jukebox, and returns what failed."""
    if step == "open":
        before = shown(block)
        press(block, "b")
        time.sleep(1)
        press(block, "enter")
        time.sleep(2)
        # Checked by what changed, not by its words, which differ between versions of Jukebox.
        left_home = "Jump back in" not in capture(block) and shown(block) != before
        return None if left_home else "Liked Songs did not open"
    if step == "shuffle":
        now = playback()
        # With nothing playing there is nothing to shuffle: "play" turns it on then.
        if now.get("playing") is not None and not now.get("shuffle"):
            # In a list "s" sorts, so shuffle is turned on from Home, and the list opened again.
            go_home(block)
            press(block, "s")
            time.sleep(2)
            do(block, "open")
            return None if playback().get("shuffle") else "shuffle is not on"
        return None
    before, song = shown(block), playback().get("title")
    key = {"play": "enter", "lyrics": "l", "close": "l", "pause": "space", "resume": "space", "skip": "n"}[step]
    if not press(block, key):
        return f"Rex refused the key {key!r}"
    time.sleep(3)
    now = playback()
    if step in ("play", "resume") and not now.get("playing"):
        return "nothing plays"
    if step == "pause" and now.get("playing"):
        return "it did not pause"
    if step == "play":
        if not go_home(block):
            return "could not go back Home"
        if not playback().get("shuffle"):
            press(block, "s")
            time.sleep(2)
            if not playback().get("shuffle"):
                return "shuffle is not on"
    if step == "skip" and now.get("title") == song:
        return "the song did not change"
    if step in ("lyrics", "close") and shown(block) == before:
        return "the lyrics view did not " + ("open" if step == "lyrics" else "close")
    return None


class Meter(threading.Thread):
    """Follows every process of Rex, Soloist and Jukebox, however short its life."""

    def __init__(self, per_second, parts):
        super().__init__(daemon=True)
        self.per_second, self.done = per_second, threading.Event()
        self.parts = parts
        self.samples, self.names = [], set()
        self.roles, self.by_role = {}, []
        # Where what is measured starts, for what runs before it to be left out.
        self.since = 0

    def run(self):
        seen, groups, me = {}, {}, os.getpid()
        first, due = True, time.perf_counter()
        start = due
        while not self.done.is_set():
            found = processes()
            for pid, parent, name in found:
                # The "rex" commands that this script runs are not Rex's cost. The apps that it starts
                # are its children too, so only those commands are skipped.
                if pid in seen or (parent == me and name == "rex.exe"):
                    continue
                group = "jukebox" if name.startswith("rexkit-jukebox") else NAMES.get(name)
                if group is None and groups.get(parent) == "jukebox":
                    group = "jukebox"  # what Jukebox starts, such as a console host
                if group and (handle := kernel.OpenProcess(0x1010, False, pid)
                              or kernel.OpenProcess(0x1000, False, pid)):
                    groups[pid] = group
                    self.names.add(name)
                    seen[pid] = (group, handle, cycles(handle) if first else 0)
                    self.roles[pid] = role(name, command_line(handle))
            first = False
            if time.perf_counter() >= due:
                alive = {p for p, _, _ in found}
                memory = dict.fromkeys(self.parts, 0.0)
                each = {}
                for pid, (group, handle, _) in seen.items():
                    one = MEMORY()
                    one.cb = C.sizeof(one)
                    if group in memory and pid in alive and kernel.K32GetProcessMemoryInfo(handle, C.byref(one), one.cb):
                        memory[group] += one.private_ws / 2**20
                        each[pid] = one.private_ws / 2**20
                used = {g: sum(cycles(h) - b for x, h, b in seen.values() if x == g) for g in self.parts}
                self.samples.append((time.perf_counter() - start, memory, used))
                self.by_role.append((each, {pid: cycles(h) - b for pid, (_, h, b) in seen.items()}))
                due += 0.5
            time.sleep(0.002)
        for _, handle, _ in seen.values():
            kernel.CloseHandle(handle)

    def processes(self):
        """Each kind of process: how many started, and what they took."""
        samples, by_role = self.samples[self.since:], self.by_role[self.since:]
        wall = samples[-1][0] - samples[0][0]
        before, after = by_role[0][1], by_role[-1][1]
        out = {}
        for pid, kind in self.roles.items():
            used = after.get(pid, 0) - before.get(pid, 0)
            memory = sum(each.get(pid, 0) for each, _ in by_role) / len(by_role)
            one = out.setdefault(kind, {"started": 0, "cpu_pct": 0.0, "average_mb": 0.0})
            one["started"] += pid not in before
            one["cpu_pct"] += 100 * used / self.per_second / wall
            one["average_mb"] += memory
        return {kind: {key: round(value, 3) for key, value in one.items()}
                for kind, one in sorted(out.items()) if any(one.values())}

    def figures(self):
        """Memory in MB and CPU as a share of one core, for each part and for all of them."""
        samples = self.samples[self.since:]
        wall = samples[-1][0] - samples[0][0]
        out = {}
        for name, parts in [(g, (g,)) for g in self.parts] + [("total", self.parts)]:
            memory = [sum(m[g] for g in parts) for _, m, _ in samples]
            used = sum(samples[-1][2].get(g, 0) - samples[0][2].get(g, 0) for g in parts)
            out[name] = {"average_mb": round(sum(memory) / len(memory), 1),
                         "peak_mb": round(max(memory), 1),
                         "end_mb": round(sum(memory[-20:]) / len(memory[-20:]), 1),
                         "cpu_pct": round(100 * used / self.per_second / wall, 2)}
        return out


def session(app, block, scenario, seconds):
    """A time of use while measuring. Returns the figures, each kind of process's share, what failed
    and what disturbed it."""
    per_second = cycles_per_second()
    zero = countdown(app) + COUNTDOWN
    meter, wrong, notes = Meter(per_second, PARTS[app]), [], set()
    stamp = last_input()
    meter.start()

    def wait(until):
        while time.perf_counter() - zero < until:
            # Never stop early: say at the end what disturbed it.
            if app != "spotify" and last_input() != stamp:
                notes.add("the keyboard or mouse was used")
            if front() != WINDOWS[app]:
                notes.add("another window was in front for a while")
            time.sleep(0.2)

    idle = app == "rex"
    steps = [] if idle else SCENARIOS[scenario]
    quiet = scenario != "active" and not idle
    show(state=f"{TITLES[app]}: running", now="Nothing to do. Hands off." if idle else "Home", next="")
    for at, step, words in steps:
        coming = f"In {{}} s: {words}"
        while (left := at - (time.perf_counter() - zero)) > 0:
            show(next=coming.format(round(left)))
            wait(min(at, time.perf_counter() - zero + 0.5))
        late = time.perf_counter() - zero - at
        show(now=words, next="")
        say(f"{at:3} s", words)
        if late > 5:
            wrong.append(f"step {step} came {late:.0f} s late")
        if app == "jukebox" and (failed := do(block, step)):
            wrong.append(f"at {at} s, {failed}")
    if quiet:
        wait(steps[-1][0] + SETTLE)
        meter.since = len(meter.samples)
    wait(time.perf_counter() - zero + seconds if quiet else seconds)
    show(end=time.perf_counter())
    meter.done.set()
    meter.join()
    if WINDOWS[app] not in meter.names:
        wrong.append(f"{WINDOWS[app]} was not measured")
    return meter.figures(), meter.processes(), wrong, sorted(notes)


def build():
    """What was measured, without anything that names the computer or its user."""
    program = shutil.which("rexkit-jukebox")
    digest = None
    if program:
        with open(program, "rb") as file:
            digest = hashlib.sha256(file.read()).hexdigest()[:12]
    return {"date": time.strftime("%Y-%m-%d %H:%M"), "jukebox_sha256": digest, "threads": os.cpu_count()}


def rows(result, earlier=None):
    """Jukebox beside the Spotify app, then what Jukebox's total is made of."""
    columns = [("jukebox", "total", "Jukebox"), ("rex", "total", "Rex alone"),
               ("added", "total", "Jukebox adds to Rex"), ("spotify", "total", "Spotify app")]
    columns += [("jukebox", part, "of it: " + part) for part in PARTS["jukebox"]]
    figures = dict(result["figures"])
    if "jukebox" in figures and "rex" in figures:
        with_it, without = figures["jukebox"]["total"], figures["rex"]["total"]
        figures["added"] = {"total": {key: round(with_it[key] - without[key], 2) for key in with_it}}
    columns = [c for c in columns if c[0] in figures]
    out = [[""] + [name for _, _, name in columns]]
    for key, name in (("average_mb", "Average MB"), ("peak_mb", "Peak MB"), ("end_mb", "End MB"),
                      ("cpu_pct", "CPU, of one core")):
        cells = [name]
        for app, part, _ in columns:
            value = figures[app][part][key]
            cell = f"{value:.2f}%" if key == "cpu_pct" else f"{value:.1f}"
            if earlier and app in earlier["figures"]:
                cell += f" ({value - earlier['figures'][app][part][key]:+.1f})"
            cells.append(cell)
        out.append(cells)
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--only", choices=("jukebox", "rex", "spotify"))
    parser.add_argument("--out", help="where to write the result (default: bench-results/<time>.json)")
    parser.add_argument("--compare", help="an earlier result, to show the change from it")
    parser.add_argument("--no-page", action="store_true", help="don't open the timer page")
    parser.add_argument("--scenario", choices=SCENARIOS, default="active")
    parser.add_argument("--seconds", type=int, default=SECONDS, help="how long to measure")
    parser.add_argument("--pictures", choices=("off",), help="measure with pictures turned off")
    args = parser.parse_args()
    if sys.platform != "win32":
        sys.exit("this measures with Windows' own counters, so it runs on Windows only")
    global kernel, user, ntdll
    kernel, user = windows()
    ntdll = C.WinDLL("ntdll")
    ntdll.NtQueryInformationProcess.argtypes = [W.HANDLE, C.c_int, C.c_void_p, W.ULONG,
                                                C.POINTER(W.ULONG)]
    kernel.GetCurrentThread.restype = W.HANDLE
    kernel.QueryThreadCycleTime.argtypes = [W.HANDLE, C.POINTER(C.c_ulonglong)]
    if inside_rex():
        sys.exit("run this from a terminal outside Rex: it closes Rex")
    earlier = None
    if args.compare:
        with open(args.compare, encoding="utf-8") as file:
            earlier = json.load(file)
    if not args.no_page:
        open_timer()
    quiet = SCENARIOS[args.scenario][-1][0] + SETTLE if args.scenario != "active" else 0
    show(length=quiet + args.seconds + COUNTDOWN)
    figures, shares, wrong, notes = {}, {}, [], []
    apps = [args.only] if args.only else ["jukebox", "rex", "spotify"]
    # Found before anything is closed, so that a missing program is said at once.
    rexapp = program_path("rexapp.exe", r"%ProgramFiles%\Superlogical\Rex\rexapp.exe")
    programs = {
        "jukebox": rexapp,
        "rex": rexapp,
        "spotify": program_path("spotify.exe", r"%APPDATA%\Spotify\Spotify.exe",
                                r"%LOCALAPPDATA%\Microsoft\WindowsApps\Spotify.exe"),
    }
    if missing := [TITLES[app] for app in apps if not programs[app]]:
        sys.exit(f"not found: {', '.join(missing)}")
    say("WARNING: closing Rex, Soloist and Spotify")
    pictures_were_off = setting("pictures_off")
    if args.pictures:
        subprocess.run(["rexkit-jukebox", "pictures", "off"], check=True)
        atexit.register(lambda: pictures_were_off or subprocess.run(["rexkit-jukebox", "pictures", "on"]))
    for app in apps:
        try:
            show(state=f"{TITLES[app]}: restarting", start=None, end=None, next="",
                 now="Closing everything and starting fresh. About half a minute.")
            close_everything()
            if app == "jukebox":
                block = start_jukebox(programs[app])
            else:
                (start_rex if app == "rex" else start_spotify)(programs[app])
                block = None
            figures[app], shares[app], failed, disturbed = session(app, block, args.scenario,
                                                                  args.seconds)
            wrong += [f"{TITLES[app]}: {one}" for one in failed]
            notes += [f"{TITLES[app]}: {one}" for one in disturbed]
        except SystemExit as error:  # keep what the other app gave
            wrong.append(f"{TITLES[app]}: {error}")
            say(wrong[-1])
    if not figures:
        show(bad=True, state="stopped", now="; ".join(wrong), next="")
        time.sleep(2)
        sys.exit(1)
    result = {"build": build(), "seconds": args.seconds, "scenario": args.scenario,
              "pictures": args.pictures or "on", "invalid": wrong, "notes": notes,
              "figures": figures, "processes": shares}
    out = args.out or os.path.join("bench-results", time.strftime("%Y%m%d-%H%M%S") + ".json")
    os.makedirs(os.path.dirname(out) or ".", exist_ok=True)
    with open(out, "w", encoding="utf-8") as file:
        json.dump(result, file, indent=1)
    table = rows(result, earlier)
    print()
    for number, row in enumerate(table):
        print("| " + " | ".join(row) + " |")
        if not number:
            print("| --- " * len(row) + "|")
    for app, kinds in shares.items():
        print(f"\n{TITLES[app]}, by process:\n\n| Process | Started | CPU | Average MB |")
        print("| --- | --- | --- | --- |")
        for kind, one in kinds.items():
            print(f"| {kind} | {one['started']:.0f} | {one['cpu_pct']:.2f}% | {one['average_mb']:.1f} |")
    print()
    for note in notes:
        say("note:", note)
    say("INVALID: " + "; ".join(wrong) if wrong else "every step worked", "- saved to", out)
    show(state="a step failed" if wrong else "done", bad=bool(wrong), rows=table, next="",
         now="; ".join(wrong + notes) or "Finished. You can use the computer again.")
    time.sleep(3)  # for the page to read the end
    sys.exit(1 if wrong else 0)


if __name__ == "__main__":
    main()
