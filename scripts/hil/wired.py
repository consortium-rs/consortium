# Copyright 2026-2027 Ethan Wu
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#
# SPDX-License-Identifier: Apache-2.0
"""COM-A3 external Linux peer. Start before remoteproc. No third-party packages."""

import argparse
import contextlib
import os
import secrets
import signal
import socket
import struct
import sys
import termios
import time
import tty
import zlib

# Command -> SensorReading, postcard, MTU 128. The Rust integration test
# checks this independent peer against the actual derived fingerprint.
SCHEMA = 0x50B0B687361B6F3D
HELLO = struct.Struct("<4sQI")


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def varint(value):
    out = bytearray()
    while value >= 128:
        out.append(128 | (value & 127))
        value >>= 7
    out.append(value)
    return bytes(out)


class Uart:
    def __init__(self, reader, writer):
        self.read = reader
        self.write = writer

    def send(self, data, control=False, *, bad_crc=False, channel=7):
        body = bytes([channel ^ (255 if control else 0)]) + data
        body += struct.pack("<I", zlib.crc32(body) ^ int(bad_crc))
        # Every frame here is shorter than one full 254-byte COBS run.
        wire = b"".join(bytes([len(x) + 1]) + x for x in body.split(b"\0"))
        self.write(wire + b"\0")

    def recv(self, control=False):
        body = bytearray()
        while True:
            code = self.read(1)[0]
            if code == 0:
                break
            if body:
                body.append(0)
            block = self.read(code - 1)
            require(b"\0" not in block, "truncated COBS run")
            body.extend(block)
            require(len(body) <= 133, "oversize UART frame")
        require(len(body) >= 5 and body[0] == (248 if control else 7), "UART channel")
        require(body[-4:] == struct.pack("<I", zlib.crc32(body[:-4])), "UART CRC")
        return bytes(body[1:-4])

    def corrupt(self):
        self.send(b"bad", bad_crc=True)

    def foreign(self):
        self.send(b"foreign", channel=8)


class Can:
    def __init__(self, reader, writer, fd):
        self.read = reader
        self.write = writer
        self.cap = 64 if fd else 8
        self.frame = struct.Struct(f"=IBB2x{self.cap}s")

    def put(self, payload, identifier=0x221):
        length = len(payload)
        if length > 8:
            length = next(n for n in (12, 16, 20, 24, 32, 48, 64) if n >= length)
        self.write(self.frame.pack(identifier, length, int(self.cap == 64), payload))

    def get(self):
        ident, length, flags, data = self.frame.unpack(self.read(self.frame.size))
        require(ident == 0x220 and 0 < length <= self.cap, "CAN identifier or length")
        if self.cap == 64:
            require(flags & 1, "FD frame without bit-rate switching")
        return data[:length]

    def send(self, data, control=False):
        size = self.cap - 1
        if control:
            for i, offset in enumerate(range(0, len(data), size)):
                last = offset + size >= len(data)
                self.put(
                    bytes([0xC0 | (0x20 if last else 0) | i])
                    + data[offset : offset + size]
                )
        elif len(data) <= size:
            self.put(bytes([len(data)]) + data)
        else:
            self.put(struct.pack("<BH", 0x40, len(data)) + data[: size - 2])
            for i, offset in enumerate(range(size - 2, len(data), size), 1):
                self.put(bytes([0x80 | i]) + data[offset : offset + size])

    def recv(self, control=False):
        frame = self.get()
        if control:
            data = bytearray()
            for i in range(3):
                require(frame[0] & 0xDF == 0xC0 | i, "CAN control sequence")
                data.extend(frame[1:])
                if frame[0] & 0x20:
                    require(
                        len(data) >= HELLO.size and not any(data[HELLO.size :]),
                        "hello padding",
                    )
                    return bytes(data[: HELLO.size])
                frame = self.get()
            raise ValueError("unterminated hello")
        if frame[0] < 64:
            length, data = frame[0], frame[1:]
        else:
            require(frame[0] == 0x40, "expected CAN first segment")
            length = int.from_bytes(frame[1:3], "little")
            require(self.cap <= length <= 128, "CAN declared length")
            data = frame[3:]
            seq = 1
            while len(data) < length:
                frame = self.get()
                require(frame[0] == 0x80 | seq and len(frame) > 1, "CAN sequence gap")
                data += frame[1:]
                seq += 1
        require(len(data) >= length and not any(data[length:]), "CAN length or padding")
        return data[:length]

    def corrupt(self):
        # Missing continuation 1. Accepting 2 would deliver a bogus message.
        self.put(struct.pack("<BH", 0x40, self.cap) + bytes(self.cap - 3))
        self.put(b"\x82bad")

    def foreign(self):
        self.put(b"\x03bad", 0x222)


def exercise(link):
    def hello():
        kind, schema, nonce = HELLO.unpack(link.recv(True))
        require((kind, schema) == (b"CIHH", SCHEMA), "unexpected hello or schema")
        return nonce

    def ack(nonce, schema=SCHEMA):
        link.send(HELLO.pack(b"CIHA", schema, nonce), True)

    def marker(stage):
        link.send(bytes([stage]))
        require(link.recv() == bytes([stage]), f"W{stage} wrong response")

    def passed(stage, details=""):
        print(f"PEER W{stage} PASS {details}".rstrip(), flush=True)
        signal.alarm(15)

    # Wait up to two minutes for the operator to start the board.
    signal.alarm(120)
    nonce = hello()
    signal.alarm(15)
    time.sleep(0.5)
    ack(nonce)
    start = time.monotonic_ns()
    for seq in range(16):
        value = (seq - 8) * 1001
        command = varint((value << 1) ^ (value >> 31))
        link.send(command)
        require(link.recv() == command + varint(seq), "W2 typed response")
    elapsed = time.monotonic_ns() - start
    passed(5, "delayed first response 500 ms")
    passed(2, f"mean_rtt_us={elapsed / 16000:.1f}")

    mismatch = hello()
    require(mismatch != nonce, "stale mismatch round")
    ack(mismatch, SCHEMA ^ 1)
    lost = hello()
    require(lost != mismatch, "no new hello after mismatch")
    passed(1, f"schema={SCHEMA:#x} mismatch followed by fresh hello")
    # Withhold the ACK. A new independently initiated hello must unblock the MCU.
    challenge = secrets.randbits(32)
    link.send(HELLO.pack(b"CIHH", SCHEMA, challenge), True)
    require(link.recv(True) == HELLO.pack(b"CIHA", SCHEMA, challenge), "W6 missing ACK")
    passed(6)

    for length in (0, 1, 7, 8, 9, 63, 64, 127, 128):
        payload = bytes(range(length))
        link.send(payload)
        require(link.recv() == payload, f"W3 echo length {length}")
    start = time.monotonic_ns()
    for seq in range(256):
        require(link.recv() == bytes([seq]) * 128, f"W4 burst sequence {seq}")
    elapsed = time.monotonic_ns() - start
    marker(4)
    passed(3, "boundary echoes intact")
    passed(4, f"bytes=32768 bytes_per_second={32768 * 10**9 // elapsed}")

    for stage, inject in [(7, link.corrupt), (8, link.foreign)]:
        inject()
        time.sleep(0.02)
        marker(stage)
        passed(stage)

    restart = hello()
    require(restart != lost, "W9 nonce reused")
    ack(lost, SCHEMA ^ 1)
    ack(restart)
    marker(9)
    link.send(b"done")
    passed(9)
    signal.alarm(0)


@contextlib.contextmanager
def device(mode, path):
    if mode == "ipc-uart":
        with open(path, "r+b", buffering=0) as port:
            saved = termios.tcgetattr(port)
            try:
                tty.setraw(port)
                config = termios.tcgetattr(port)
                config[2] &= ~(termios.CRTSCTS | termios.CSTOPB)
                config[2] |= termios.CLOCAL | termios.CREAD
                config[4] = config[5] = termios.B115200
                termios.tcsetattr(port, termios.TCSAFLUSH, config)

                def read(size):
                    data = bytearray()
                    while len(data) < size:
                        chunk = port.read(size - len(data))
                        require(chunk, "UART disconnected")
                        data.extend(chunk)
                    return data

                def write(data):
                    while data:
                        n = port.write(data)
                        require(n, "UART write stalled")
                        data = data[n:]

                yield Uart(read, write)
            finally:
                termios.tcsetattr(port, termios.TCSANOW, saved)
    else:
        fd = mode == "ipc-can-fd"
        with socket.socket(socket.AF_CAN, socket.SOCK_RAW, socket.CAN_RAW) as bus:
            bus.setsockopt(
                socket.SOL_CAN_RAW,
                socket.CAN_RAW_FILTER,
                struct.pack("=II", 0x220, 0xFFFFFFFF),
            )
            if fd:
                bus.setsockopt(socket.SOL_CAN_RAW, socket.CAN_RAW_FD_FRAMES, 1)
            bus.bind((path,))
            yield Can(lambda _: bus.recv(72), bus.send, fd)


def timeout(*_):
    raise TimeoutError("wire deadline expired")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["ipc-uart", "ipc-can", "ipc-can-fd"])
    parser.add_argument("device")
    args = parser.parse_args()
    signal.signal(signal.SIGALRM, timeout)
    try:
        with device(args.mode, args.device) as link:
            print(f"READY {os.uname().nodename} {args.mode} {args.device}", flush=True)
            exercise(link)
        print("PEER RESULT PASS")
    except (OSError, ValueError, IndexError, struct.error) as error:
        sys.exit(f"PEER RESULT FAIL {error}")
