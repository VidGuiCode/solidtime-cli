"""Drive the timer actions in a real terminal without a display server."""

import errno
import fcntl
import os
import pty
import select
import signal
import struct
import sys
import termios
import time


def stop_timer(description, *command):
    pid, terminal = pty.fork()
    if pid == 0:
        fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 35, 120, 0, 0))
        os.execv(command[0], command)

    transcript = bytearray()
    position = 0
    deadline = time.monotonic() + 15

    def read_terminal():
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([terminal], [], [], remaining)[0]:
            raise TimeoutError("Timed out waiting for the dashboard")
        try:
            return os.read(terminal, 65536)
        except OSError as error:
            if error.errno != errno.EIO:
                raise
            return b""

    def expect(text):
        nonlocal position
        marker = text.encode()
        while (match := transcript.find(marker, position)) < 0:
            chunk = read_terminal()
            if not chunk:
                raise RuntimeError(f"Dashboard closed before showing {text!r}")
            transcript.extend(chunk)
        position = match + len(marker)

    try:
        expect(description)
        os.write(terminal, b"s")
        expect("Stop and log this timer now?")
        os.write(terminal, b"\r")
        expect("Stopped ·")
        os.write(terminal, b"q")

        while chunk := read_terminal():
            transcript.extend(chunk)
        _, status = os.waitpid(pid, 0)
        pid = 0
        if status != 0:
            raise RuntimeError(f"Dashboard exited with wait status {status}")
    except Exception:
        print(repr(bytes(transcript[-2000:])), file=sys.stderr)
        raise
    finally:
        os.close(terminal)
        if pid:
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            os.waitpid(pid, 0)


if __name__ == "__main__":
    stop_timer(*sys.argv[1:])
