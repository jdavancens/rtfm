#!/usr/bin/env python3
"""Drive rtfm inside a pty and print the final screen.

The TUI needs a real terminal with a known size, so `script` and plain pipes
cannot check the rendered output. This harness allocates a pty, sets its size,
sends keystrokes, then replays the captured bytes through a terminal emulator
to show the screen the user would see.

Usage:
    dev/pty_run.py [--keys jjjq] [--size 80x24] [--] <rtfm args...>
"""

import argparse
import os
import pty
import select
import signal
import sys
import termios
import time
import fcntl
import struct


def atomic_write(path, text):
    """Write by rename, the way a real editor saves.

    This is the case that breaks a watcher registered on the file's inode.
    """
    tmp = path + ".tmp"
    with open(tmp, "w") as f:
        f.write(text)
    os.replace(tmp, path)


def run(cmd, keys, cols, rows, settle=0.35, edit=None):
    pid, fd = pty.fork()
    if pid == 0:
        os.execvp(cmd[0], cmd)

    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

    out = bytearray()

    def pump(seconds):
        end = time.time() + seconds
        while time.time() < end:
            r, _, _ = select.select([fd], [], [], 0.05)
            if r:
                try:
                    chunk = os.read(fd, 65536)
                except OSError:
                    return False
                if not chunk:
                    return False
                out.extend(chunk)
        return True

    pump(settle)
    for k in keys:
        try:
            os.write(fd, k.encode())
        except OSError:
            break
        pump(0.12)
    pump(settle)

    if edit:
        path, _, text = edit.partition("=")
        atomic_write(path, text.replace("\\n", "\n"))
        # Long enough for the debounce window plus a redraw.
        pump(0.8)

    try:
        os.kill(pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        os.waitpid(pid, 0)
    except ChildProcessError:
        pass
    os.close(fd)
    return bytes(out)


def render(data, cols, rows):
    """Replay the byte stream onto a screen grid."""
    try:
        import pyte
    except ImportError:
        return None
    screen = pyte.Screen(cols, rows)
    stream = pyte.Stream(screen)
    stream.feed(data.decode("utf-8", "replace"))

    # Read the buffer directly. `screen.display` calls wcwidth(char[0]) and
    # raises IndexError on an empty cell, which happens with wide characters.
    out = []
    for y in range(screen.lines):
        line = screen.buffer[y]
        out.append("".join(line[x].data or " " for x in range(screen.columns)))
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--keys", default="q")
    ap.add_argument("--size", default="80x24")
    ap.add_argument("--raw", action="store_true", help="dump raw bytes instead")
    ap.add_argument(
        "--edit",
        metavar="PATH=TEXT",
        help="after the keys are sent, write TEXT to PATH by atomic rename, "
        "then wait. Used to exercise --watch.",
    )
    ap.add_argument("args", nargs=argparse.REMAINDER)
    a = ap.parse_args()

    cols, rows = (int(x) for x in a.size.split("x"))
    args = [x for x in a.args if x != "--"]
    data = run(["./target/debug/rtfm"] + args, a.keys, cols, rows, edit=a.edit)

    if a.raw:
        sys.stdout.write(repr(data))
        return

    lines = render(data, cols, rows)
    if lines is None:
        sys.stderr.write("pyte not installed; showing raw bytes\n")
        sys.stdout.write(repr(data))
        return

    print("+" + "-" * cols + "+")
    for line in lines:
        print("|" + line.ljust(cols) + "|")
    print("+" + "-" * cols + "+")


if __name__ == "__main__":
    main()
