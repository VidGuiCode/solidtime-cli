"""Drive the timer actions in a real terminal without a display server."""

import codecs
import errno
import json
import os
import re
import select
import sys
import time
import unicodedata

if os.name != "nt":
    import fcntl
    import pty
    import signal
    import struct
    import termios


class Screen:
    """Read the cursor-addressed character updates emitted by Ratatui."""

    csi = re.compile(r"\x1b\[([0-?]*)([ -/]*)([@-~])")

    def __init__(self, rows=35, columns=120):
        self.rows, self.columns = rows, columns
        self.clear()
        self.pending = ""
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")

    def clear(self):
        self.grid = [[" "] * self.columns for _ in range(self.rows)]
        self.row = self.column = 0

    def feed(self, data):
        text = self.pending + self.decoder.decode(data)
        self.pending = ""
        i = 0
        while i < len(text):
            ch = text[i]
            if ch == "\x1b":
                match = self.csi.match(text, i)
                if not match:
                    if text[i:].startswith("\x1b[") or i + 1 == len(text):
                        self.pending = text[i:]
                        break
                    i += 2
                    continue
                args, _, action = match.groups()
                if action in ("H", "f"):
                    row, col = (args.split(";") + ["", ""])[:2]
                    self.row = min(int(row or "1") - 1, self.rows - 1)
                    self.column = min(int(col or "1") - 1, self.columns - 1)
                elif action == "J" and args in ("2", "3"):
                    self.clear()
                i = match.end()
                continue
            if ch == "\r":
                self.column = 0
            elif ch == "\n":
                self.row = min(self.row + 1, self.rows - 1)
            elif ch.isprintable() and self.column < self.columns:
                if unicodedata.combining(ch) and self.column:
                    self.grid[self.row][self.column - 1] += ch
                else:
                    self.grid[self.row][self.column] = ch
                    self.column += 1
                    if unicodedata.east_asian_width(ch) in ("W", "F") and self.column < self.columns:
                        self.grid[self.row][self.column] = ""
                        self.column += 1
            i += 1

    def text(self):
        return "\n".join("".join(row).rstrip() for row in self.grid)


class PosixTerminal:
    def __init__(self, command, rows, columns):
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))
            os.execv(command[0], command)

    def read(self, deadline):
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([self.fd], [], [], remaining)[0]:
            raise TimeoutError("Timed out waiting for the dashboard")
        try:
            return os.read(self.fd, 65536)
        except OSError as error:
            if error.errno != errno.EIO:
                raise
            return b""

    def write(self, text):
        os.write(self.fd, text.encode())

    def wait(self):
        _, status = os.waitpid(self.pid, 0)
        self.pid = 0
        return status

    def close(self):
        os.close(self.fd)
        if self.pid:
            try:
                os.kill(self.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            os.waitpid(self.pid, 0)


class WindowsTerminal:
    def __init__(self, command, rows, columns):
        from winpty import PtyProcess

        self.process = PtyProcess.spawn(command, dimensions=(rows, columns))

    def read(self, deadline):
        while time.monotonic() < deadline:
            remaining = deadline - time.monotonic()
            if not select.select([self.process], [], [], min(0.1, remaining))[0]:
                if not self.process.isalive():
                    return b""
                continue
            try:
                chunk = self.process.read(65536)
            except EOFError:
                return b""
            if chunk:
                return chunk.encode()
        raise TimeoutError("Timed out waiting for the dashboard")

    def write(self, text):
        self.process.write(text)

    def wait(self):
        return self.process.wait()

    def close(self):
        self.process.close(force=True)


def drive_terminal(steps, *command):
    rows, columns = map(int, os.environ.get("SOLIDTIME_TUI_TEST_SIZE", "35x120").split("x"))
    transport = WindowsTerminal if os.name == "nt" else PosixTerminal
    terminal = transport(command, rows, columns)
    screen = Screen(rows, columns)
    transcript = bytearray()
    position = 0
    deadline = time.monotonic() + 25

    def expect(text):
        nonlocal position
        marker = text.encode()
        if text in screen.text():
            position = len(transcript)
            return
        while (match := transcript.find(marker, position)) < 0:
            try:
                chunk = terminal.read(deadline)
            except TimeoutError as error:
                raise TimeoutError(f"Timed out waiting for {text!r}") from error
            if not chunk:
                raise RuntimeError(f"Dashboard closed before showing {text!r}")
            transcript.extend(chunk)
            screen.feed(chunk)
            if text in screen.text():
                position = len(transcript)
                return
        position = match + len(marker)

    def expect_absent(text):
        while text in screen.text():
            try:
                chunk = terminal.read(deadline)
            except TimeoutError as error:
                raise TimeoutError(f"Timed out waiting for {text!r} to disappear") from error
            if not chunk:
                raise RuntimeError(f"Dashboard closed while {text!r} was visible")
            transcript.extend(chunk)
            screen.feed(chunk)

    try:
        for step in steps:
            if "expect" in step:
                expect(step["expect"])
            elif "absent" in step:
                expect_absent(step["absent"])
            else:
                terminal.write(step["send"])
                if step["send"] == "\x1b":
                    # Keep Escape separate from the next key instead of sending Alt+key.
                    time.sleep(0.1)

        while chunk := terminal.read(deadline):
            transcript.extend(chunk)
            screen.feed(chunk)
        status = terminal.wait()
        if status != 0:
            raise RuntimeError(f"Dashboard exited with wait status {status}")
    except Exception:
        print(screen.text(), file=sys.stderr)
        raise
    finally:
        terminal.close()


if __name__ == "__main__":
    drive_terminal(json.loads(sys.argv[1]), *sys.argv[2:])
