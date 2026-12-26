"""Players for the trials on a real server. The program that plays is in SoulGuard's repository and is
taken from the commit below.
"""

import os
import pathlib
import subprocess
import threading
import time

from project import ROOT
from server import CACHE

REV = "f64b13e85f3ac342d75cef7b1bd55dbdea4db58f"

# Trials side by side ask for the program at the same time.
BUILDS = threading.Lock()


def source():
    """The folder of SoulGuard at that commit, fetched once. SOULGUARD_SOURCE names another one."""
    if given := os.environ.get("SOULGUARD_SOURCE"):
        return pathlib.Path(given)
    folder = CACHE / f"soulguard-{REV}"
    if not folder.exists():
        CACHE.mkdir(parents=True, exist_ok=True)
        part = folder.with_suffix(f".{os.getpid()}")
        address = "https://github.com/hthoene/SoulGuard"
        subprocess.run(["git", "clone", "--quiet", "--no-checkout", address, part], check=True)
        subprocess.run(["git", "-C", part, "checkout", "--quiet", REV], check=True)
        part.rename(folder)
    return folder


def build():
    """The program of a player, built once."""
    with BUILDS:
        folder = source()
        target = folder / "tester"
        manifest = folder / "scripts/tester/Cargo.toml"
        command = f"cargo build --quiet --locked --bin player --manifest-path {manifest} --target-dir {target}"
        subprocess.run(["bash", "-c", f". {ROOT}/scripts/env.sh && {command}"], check=True)
    return target / "debug/player"


class Player:
    """A player on a server. `heard` holds what the server sent, as words: `chat …`, `title …`."""

    def __init__(self, program, server, name):
        self.name, self.heard = name, []
        port = next(
            line.split("=")[1]
            for line in (server.folder / "server.properties").read_text().split("\n")
            if line.startswith("server-port=")
        )
        # Why a player could not come in stands in players.log.
        with (server.folder / "players.log").open("a") as told:
            self.process = subprocess.Popen(
                [program, port, name], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=told, text=True
            )
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        for line in self.process.stdout:
            self.heard.append(line.rstrip("\n").split(" ", 1)[1])

    def hears(self, kind, text="", start=0, seconds=10):
        """The first line of this kind with this text from `start` on, or None if it does not come."""
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            for line in self.heard[start:]:
                if line.split(" ", 1)[0] == kind and text in line:
                    return line
            time.sleep(0.02)
        return None

    def send(self, line):
        self.process.stdin.write(line + "\n")
        self.process.stdin.flush()

    def leave(self):
        self.process.stdin.close()
        self.process.wait(10)
