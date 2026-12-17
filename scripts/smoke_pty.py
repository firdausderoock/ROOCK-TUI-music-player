#!/usr/bin/env python3
"""Drive the real `roock` binary in a pseudo-terminal and dump rendered screens.

Dev-only smoke harness (needs `pyte`). Usage: smoke_pty.py <roock-binary> <out-dir> [args...]
"""
import os, pty, select, sys, time, fcntl, termios, struct, signal

import pyte

COLS, ROWS = 110, 32
binary, out_dir, *args = sys.argv[1:]
os.makedirs(out_dir, exist_ok=True)
screen = pyte.Screen(COLS, ROWS)
stream = pyte.ByteStream(screen)

pid, fd = pty.fork()
if pid == 0:
    os.environ["TERM"] = "xterm-256color"
    os.environ["COLORTERM"] = "truecolor"
    os.execv(binary, [binary, *args])
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))
os.kill(pid, signal.SIGWINCH)


def pump(seconds):
    end = time.time() + seconds
    while time.time() < end:
        r, _, _ = select.select([fd], [], [], 0.05)
        if r:
            try:
                data = os.read(fd, 65536)
            except OSError:
                return False
            if not data:
                return False
            stream.feed(data)
    return True


def dump(name):
    text = "\n".join(screen.display)
    with open(os.path.join(out_dir, name + ".txt"), "w") as f:
        f.write(text)
    print(f"===== {name} =====\n{text}\n")


def key(s, wait=0.6):
    os.write(fd, s.encode())
    pump(wait)


def resize(cols, rows):
    screen.resize(rows, cols)
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
    os.kill(pid, signal.SIGWINCH)
    pump(0.8)


steps = os.environ.get("STEPS", "play").split(",")
pump(float(os.environ.get("START_WAIT", "2.5")))
dump("01_start")
for i, step in enumerate(steps):
    name, _, arg = step.partition(":")
    if name == "key":
        key({"SPACE": " ", "ESC": "\x1b", "ENTER": "\r", "TAB": "\t", "DOWN": "\x1b[B", "RIGHT": "\x1b[C"}.get(arg, arg))
    elif name == "wait":
        pump(float(arg))
    elif name == "until":
        # Wait (max 120 s) for text on screen; prints elapsed seconds.
        t0 = time.time()
        while arg not in "\n".join(screen.display) and time.time() - t0 < 120:
            pump(0.1)
        print(f"UNTIL '{arg}': {time.time() - t0:.2f}s")
    elif name == "stats":
        # CPU% / RSS of the app as seen by ps (macOS/Linux).
        print("STATS:", os.popen(f"ps -o %cpu=,rss= -p {pid}").read().strip(), "(cpu%, rss KiB)")
    elif name == "dump":
        dump(f"{i + 2:02d}_{arg}")
    elif name == "resize":
        c, r = arg.split("x")
        resize(int(c), int(r))
t_quit = time.time()
key("q", 0.0)
while pump(0.1) and time.time() - t_quit < 30:
    pass
print(f"QUIT_TIME: {time.time() - t_quit:.2f}s")
try:
    wpid, status = os.waitpid(pid, os.WNOHANG)
except ChildProcessError:
    wpid, status = pid, 0
print("EXIT:", "running" if wpid == 0 else os.waitstatus_to_exitcode(status))
# Terminal restoration: the app must leave the alternate screen and show the cursor.
print("CURSOR_VISIBLE:", not screen.cursor.hidden)
