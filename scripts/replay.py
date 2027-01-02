#!/usr/bin/env python3
"""Times single events of the pane, each a run of the program as Rex starts it.

    cargo build --release
    python scripts/replay.py
    python scripts/replay.py --program path/to/rexkit-jukebox --runs 100

It works in a folder of its own, made of made-up songs, and needs neither Rex nor an account.
Nothing is sent anywhere: no work for the background is started. Build the program from this
version or later, as an older one starts it on Linux and macOS.
"""

import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

SIZE = (160, 45)
ROWS = 2000


def song(n):
    return {"kind": "song", "name": f"Song number {n}", "by": "Some Artist", "album": "Some Album",
            "uri": f"spotify:track:{n:022}", "image": "", "added": "2025-01-01",
            "year": 2025, "duration_ms": 200_000}


class Pane:
    def __init__(self, program):
        self.program = program
        self.home = tempfile.mkdtemp(prefix="jukebox-replay-")
        self.folder = os.path.join(self.home, "rexkit-jukebox")
        os.makedirs(self.folder)
        self.env = {**os.environ, "APPDATA": self.home, "XDG_CONFIG_HOME": self.home}
        self.env.pop("JUKEBOX_LOG", None)
        self.env["JUKEBOX_NO_BACKGROUND"] = "1"
        self.state = None
        # Not real ones: with `starts`, nothing here asks Spotify.
        self.write("tokens.json", {"client_id": "x", "access_token": "x", "refresh_token": "x",
                                   "expires_at_ms": 2**62})
        self.write("app.json", {"installed": False})
        self.write("settings.json", {"tour_seen": True})

    def write(self, name, value):
        with open(os.path.join(self.folder, name), "w", encoding="utf-8") as file:
            json.dump(value, file)

    def read(self, name):
        with open(os.path.join(self.folder, name), encoding="utf-8") as file:
            return json.load(file)

    def lines(self, request):
        """What the block's Lua sends for one event."""
        init = {"op": "init", "size": SIZE, "starts": True}
        if self.state is not None:
            init["state"] = self.state
        draw = {"op": "draw", "width": SIZE[0], "height": SIZE[1]}
        return [init, *([request] if request else []), draw, {"op": "shutdown"}]

    def run(self, lines):
        text = "".join(json.dumps(line) + "\n" for line in lines)
        done = subprocess.run([self.program], input=text.encode(), capture_output=True,
                              env=self.env, check=True)
        replies = [json.loads(line) for line in done.stdout.splitlines()]
        if len(replies) != len(lines):
            sys.exit(f"{len(replies)} replies to {len(lines)} lines: {done.stderr.decode()}")
        return replies, len(done.stdout)

    def event(self, request):
        """Does an event and keeps the state it leaves, as Rex does."""
        replies, _ = self.run(self.lines(request))
        if replies[-1].get("state") is not None:
            self.state = replies[-1]["state"]

    def timed(self, lines, runs):
        times, size = [], 0
        for _ in range(runs):
            start = time.perf_counter()
            _, size = self.run(lines)
            times.append((time.perf_counter() - start) * 1000)
        return statistics.median(times), size


def key(name):
    return {"op": "key", "event": {"key": name}}


def playing(pane, progress_ms=30_000):
    now = int(time.time() * 1000)
    pane.write("report.json", {"fetched_at_ms": now, "wait_until_ms": 0, "problem": None, "playback": {
        "title": "Song number 1", "artist": "Some Artist", "playing": True, "progress_ms": progress_ms,
        "duration_ms": 200_000, "device": "Computer", "device_id": "d", "album": "Some Album",
        "uri": "spotify:track:0000000000000000000001", "volume": 50, "shuffle": False,
        "repeat": "off"}})


def scenarios(program):
    """Each event worth timing, as (name, pane, lines)."""
    empty = Pane(program)
    yield "start and stop only", empty, [{"op": "shutdown"}]

    home = Pane(program)
    playing(home)
    home.event(None)
    yield "draw", home, home.lines(None)
    yield "tick", home, home.lines({"op": "tick", "elapsed_ms": 1000})

    long = Pane(program)
    playing(long)
    long.event(None)
    long.event(key("b"))
    # The rows of the library are made in the background, which isn't there.
    library = long.read("list.json")
    liked = {**song(0), "kind": "", "name": "Liked Songs", "uri": "", "opens": "Liked"}
    library.update(rows=[liked], loading=False)
    long.write("list.json", library)
    long.event(key("Enter"))
    listing = long.read("list.json")
    if listing.get("source") != "Liked":
        sys.exit(f"Liked Songs did not open: {listing.get('source')}")
    listing.update(rows=[song(n) for n in range(ROWS)], loading=False, next=None)
    long.write("list.json", listing)
    yield f"key in a list of {ROWS}", long, long.lines(key("Down"))

    sung = Pane(program)
    sung.write("settings.json", {"tour_seen": True, "lyrics": True})
    playing(sung)
    sung.write("lyrics.json", {"uri": "spotify:track:0000000000000000000001", "problem": None,
                               "lines": [[n * 2000, f"Line {n} of the song"] for n in range(100)]})
    sung.event(None)
    sung.event(key("l"))
    yield "draw with lyrics", sung, sung.lines(None)


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    name = "rexkit-jukebox.exe" if os.name == "nt" else "rexkit-jukebox"
    parser.add_argument("--program", default=os.path.join("target", "release", name))
    parser.add_argument("--runs", type=int, default=50)
    parser.add_argument("--out", help="write the result here as JSON")
    args = parser.parse_args()
    program = os.path.abspath(args.program)
    if not os.path.exists(program):
        sys.exit(f"not found: {program}. Run cargo build --release first.")
    results, panes = {}, []
    print("| Event | Median ms | Reply bytes |\n| --- | --- | --- |")
    for label, pane, lines in scenarios(program):
        panes.append(pane)
        # The first run pays for reading the program from disk.
        pane.run(lines)
        ms, size = pane.timed(lines, args.runs)
        results[label] = {"ms": round(ms, 2), "bytes": size}
        print(f"| {label} | {ms:.1f} | {size} |", flush=True)
    for pane in panes:
        shutil.rmtree(pane.home, ignore_errors=True)
    if args.out:
        os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
        with open(args.out, "w", encoding="utf-8") as file:
            json.dump(results, file, indent=1)


if __name__ == "__main__":
    main()
