#!/usr/bin/env python3
"""A real Soulshale server with SoulMCP, in a new world below target/server.

usage: server.py run     starts it with its console; `stop` ends it

Builds the package first; SKIP_BUILD=1 uses the one in dist/. By starting the server you accept
Minecraft's EULA (https://aka.ms/MinecraftEULA). SOULSHALE names another program of the server than
the pinned release. `agents.py` tries SoulMCP as an agent does, `extensions.py` with another plugin.
"""

import atexit
import fcntl
import hashlib
import os
import pathlib
import platform
import re
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
import urllib.request

from project import ID, ROOT, TARGET

# No release has the plugin interface of this branch yet: until then SOULSHALE names a server that has it.
RELEASE = "0.1.0-beta.39"
GAME = "26.4.1"
BUILDS = {
    ("Linux", "x86_64"): ("linux-x86_64-gnu", "707b0efe4b9279966cfadf1fce92de9132593a3b30dc22ce1ed2e01c07f987d4"),
    ("Linux", "aarch64"): ("linux-aarch64-gnu", "21b9d6bf865629d586b512fb4ef2f5088d69dea4534636105a64588a8a8efd02"),
    ("Darwin", "arm64"): ("macos-aarch64", "ce3de8419a689b6ddeb1e8a738ed69d31c1e0242f2c96eb3e211d862efe16a52"),
    ("Darwin", "x86_64"): ("macos-x86_64", "ff57383f2ddebff1b2331afbdd420784cc4b03f5a9c05d28a0b80f1cc5d271b7"),
}
SETTINGS = """online-mode=false
level-type=minecraft\\:flat
level-seed=1
gamemode=creative
allow-flight=true
spawn-protection=0
spawn-monsters=false
max-tick-time=-1
pause-when-empty-seconds=-1
"""
CACHE = pathlib.Path(os.environ.get("XDG_CACHE_HOME") or pathlib.Path.home() / ".cache") / "soulshale-plugin-tools"
START_SECONDS = 120
STOP_SECONDS = 60


def fetch(url, name, sha256):
    """A file, downloaded once and checked."""
    file = CACHE / name
    if not file.exists():
        CACHE.mkdir(parents=True, exist_ok=True)
        print(f"downloading {url}", flush=True)
        with urllib.request.urlopen(url) as answer:
            content = answer.read()
        if hashlib.sha256(content).hexdigest() != sha256:
            sys.exit(f"{url}: another SHA-256 than expected")
        part = file.with_name(f"{name}.{os.getpid()}")
        part.write_bytes(content)
        part.chmod(0o755)
        part.replace(file)
    return file


def server_program():
    """The pinned release, or the program SOULSHALE names."""
    if own := os.environ.get("SOULSHALE"):
        return pathlib.Path(own).resolve()
    key = (platform.system(), platform.machine())
    if key not in BUILDS:
        sys.exit(f"no server build for {key}")
    build, sha256 = BUILDS[key]
    name = f"soulshale-{RELEASE}-mc{GAME}-{build}"
    url = f"https://github.com/hthoene/soulshale/releases/download/v{RELEASE}%2Bmc{GAME}/{name}"
    return fetch(url, name, sha256)


STARTED = []


@atexit.register
def end_servers():
    """Left behind, one would go on saving into the folder of the next one, whose own save fails."""
    for server in STARTED:
        server.process.kill()
    for server in STARTED:
        server.process.wait(5)


def end_by_signal(number, _):
    end_servers()
    # At once: the other threads would go on with their trials first.
    os._exit(128 + number)


class Server:
    """A running server; its console output is kept in console.log and, since the last start, in
    `lines`, and what did not go as it should in `failed`."""

    reader = None

    def start(self, name, files, console=False, wait=START_SECONDS):
        """In a folder with this name; `files` says what is copied into which folder below it."""
        self.folder = TARGET / "server" / name
        self.name, self.failed, self.trial = name, [], threading.current_thread()
        self.claim().close()
        # Minecraft's data stays unpacked for the next start, everything else is new.
        for entry in self.folder.glob("*"):
            if entry.name != "cache":
                shutil.rmtree(entry) if entry.is_dir() else entry.unlink()
        for place, sources in files.items():
            (self.folder / place).mkdir(parents=True, exist_ok=True)
            for source in sources:
                if source.is_dir():
                    shutil.copytree(source, self.folder / place / source.name)
                else:
                    shutil.copy(source, self.folder / place)
        with socket.socket() as free:
            free.bind(("127.0.0.1", 0))
            port = 25565 if console else free.getsockname()[1]
        (self.folder / "eula.txt").write_text("eula=true\n")
        (self.folder / "server.properties").write_text(f"server-port={port}\n{SETTINGS}")
        self.run(console, wait)

    def claim(self):
        """The lock of the folder. The server inherits it, so that it lasts as long as the server
        does, even if this program is killed. The server's own lock lies in the folder we clear."""
        self.folder.parent.mkdir(parents=True, exist_ok=True)
        lock = open(self.folder.with_name(f"{self.folder.name}.lock"), "a+")
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            lock.seek(0)
            sys.exit(f"process {lock.read()} is a server that still runs in {self.folder}: end it first")
        return lock

    def run(self, console=False, wait=START_SECONDS):
        """Starts the program, again after a stop, with everything as it was left."""
        if self.reader:
            # It still says of a killed server that it has ended, which must not count for this one.
            self.reader.join()
        self.lines, self.has_ended = [], False
        self.news = threading.Condition()
        lock = self.claim()
        self.process = subprocess.Popen(
            [server_program()],
            cwd=self.folder,
            stdin=None if console else subprocess.PIPE,
            stdout=None if console else subprocess.PIPE,
            stderr=None if console else subprocess.STDOUT,
            text=True,
            errors="replace",
            pass_fds=[lock.fileno()],
        )
        lock.truncate(0)
        lock.write(str(self.process.pid))
        lock.close()
        if not console:
            if self not in STARTED:
                STARTED.append(self)
            self.reader = threading.Thread(target=self.read, daemon=True)
            self.reader.start()
            self.wait_for(r"Done \(", wait)

    def read(self):
        process = self.process
        with open(self.folder / "console.log", "a") as log:
            for line in process.stdout:
                line = re.sub(r"\x1b\[[0-9;]*m", "", line.rstrip())
                print(line, file=log, flush=True)
                with self.news:
                    self.lines.append(line)
                    self.news.notify_all()
        with self.news:
            # Another one may run by now.
            self.has_ended |= process is self.process
            self.news.notify_all()

    def wait_for(self, pattern, seconds, start=0):
        """The first line from `start` on that matches."""

        def find():
            return next((l for l in self.lines[start:] if re.search(pattern, l)), None)

        with self.news:
            # Nothing more comes of a server that has ended.
            self.news.wait_for(lambda: find() or self.has_ended, seconds)
            if line := find():
                return line
        self.process.kill()
        tail = "\n".join(self.lines[-30:])
        sys.exit(f"no line like {pattern!r} within {seconds} s:\n{tail}")

    def say(self, command):
        start = len(self.lines)
        self.process.stdin.write(command + "\n")
        self.process.stdin.flush()
        return start

    def expect(self, what, command, pattern, seconds=20):
        """Types a command until its answer fits: a plugin may still be starting. Goes on after a
        miss, so that one run shows all of them."""

        def find():
            return next((l for l in self.lines[start:] if re.search(pattern, l)), None)

        end, first = time.monotonic() + seconds, len(self.lines)
        while time.monotonic() < end:
            start = self.say(command)
            with self.news:
                if line := self.news.wait_for(find, 1) and find():
                    line = re.sub(r"^.*?(INFO|WARN|ERROR)\S*\s*", "", line)
                    return report("ok ", f"{self.name}: {what}:", line)
        self.failed.append(what)
        said = "\n     ".join(self.lines[first:][-8:])
        report("FAILED", f"{self.name}: {what}: no line like {pattern!r} in\n     {said}")

    def check(self, what, is_right, seen):
        """Something beside the console that has to be right."""
        if is_right:
            return report("ok ", f"{self.name}: {what}")
        self.failed.append(what)
        report("FAILED", f"{self.name}: {what}: {seen}")

    def stop(self):
        self.process.stdin.write("stop\n")
        self.process.stdin.flush()
        try:
            code = self.process.wait(STOP_SECONDS)
        except subprocess.TimeoutExpired:
            self.process.kill()
            sys.exit(f"the server did not stop within {STOP_SECONDS} s")
        if code:
            sys.exit(f"the server ended with {code}, see {self.folder / 'console.log'}")


def keep_logs():
    """Copies what the servers of this trial have said to where the next run does not clear it."""
    for server in STARTED:
        log = server.folder / "console.log"
        if server.trial is threading.current_thread() and log.exists():
            kept = TARGET / "server/failed" / f"{server.folder.name}-{time.strftime('%Y%m%d-%H%M%S')}.log"
            kept.parent.mkdir(exist_ok=True)
            shutil.copy(log, kept)
            report("the whole log:", kept)


def trials(run, names):
    """Runs `run` for each name side by side; it gives back the server it tried. Ends the program if
    something was not as it should."""
    failed = []
    signal.signal(signal.SIGTERM, end_by_signal)

    def one(name):
        try:
            wrong = [f"{name}: {what}" for what in run(name).failed]
        except (SystemExit, Exception) as end:
            wrong = [f"{name}: {type(end).__name__} {end}"]
        if wrong:
            keep_logs()
            failed.extend(wrong)

    threads = [threading.Thread(target=one, args=(name,)) for name in names]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    if failed:
        sys.exit("FAILED\n" + "\n".join(failed))
    print("all well:", *names)


def report(*words):
    # In one piece, since both builds are tried at the same time.
    sys.stdout.write(" ".join(str(word) for word in words) + "\n")
    sys.stdout.flush()


def build(plugin, *kinds):
    """The packages of a plugin of this repository, such as `examples/shop`; `.` is SoulMCP."""
    if not os.environ.get("SKIP_BUILD"):
        for kind in kinds:
            env = os.environ | {"PLUGIN": plugin}
            subprocess.run([ROOT / "scripts/package.sh", f"--{kind}"], check=True, env=env)


if __name__ == "__main__":
    if sys.argv[1:] != ["run"]:
        sys.exit(__doc__)
    build(".", "native")
    server = Server()
    server.start("run", {"plugins": [ROOT / "dist" / f"{ID}.soul"]}, console=True)
    server.process.wait()
