#!/usr/bin/env python3
"""
Open Euro Truck Multiplayer Server integration tests.
服务端集成测试：连接、玩家列表、聊天、PING、车辆状态和断线。
Only Python's standard library is used; Python is not a server runtime dependency.
"""

import os
import signal
import socket
import subprocess
import sys
import tempfile
import time


def receive_line(connection, timeout=3.0):
    """Receive one LF-delimited protocol line."""
    connection.settimeout(timeout)
    data = bytearray()
    while True:
        chunk = connection.recv(1)
        if not chunk:
            if data:
                raise AssertionError("Connection closed in the middle of a line")
            return None
        if chunk == b"\n":
            return data.rstrip(b"\r").decode("utf-8")
        data.extend(chunk)
        if len(data) > 4096:
            raise AssertionError("Server sent a line larger than 4096 bytes")


def expect_prefix(connection, prefix):
    line = receive_line(connection)
    if line is None or not line.startswith(prefix):
        raise AssertionError("Expected {!r}, received {!r}".format(prefix, line))
    return line


def connect_when_ready(port, process):
    deadline = time.monotonic() + 5.0
    last_error = None
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise AssertionError("Server exited early with code {}".format(process.returncode))
        try:
            return socket.create_connection(("127.0.0.1", port), timeout=0.5)
        except OSError as error:
            last_error = error
            time.sleep(0.05)
    raise AssertionError("Server did not listen in time: {}".format(last_error))


def connect_player(port, process, nickname):
    connection = connect_when_ready(port, process)
    connection.sendall(("HELLO\t1\t{}\n".format(nickname)).encode("utf-8"))
    welcome = expect_prefix(connection, "WELCOME\t1\t")
    expect_prefix(connection, "PLAYERS_BEGIN")
    players = []
    while True:
        line = receive_line(connection)
        if line == "PLAYERS_END":
            break
        if line is None:
            raise AssertionError("Server closed during the initial player list")
        players.append(line)
    return connection, welcome, players


def run_test(server_binary):
    # Reserve a free localhost port, then release it before starting the server.
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]

    process = None
    first = None
    second = None
    with tempfile.TemporaryDirectory(prefix="oetm-server-test-") as directory:
        config = os.path.join(directory, "server.ini")
        with open(config, "w", encoding="utf-8") as output:
            output.write(
                "host=127.0.0.1\n"
                "port={}\n"
                "server_name=OETM Integration Test\n"
                "max_players=2\n".format(port)
            )

        process = subprocess.Popen(
            [server_binary, "--config", config],
            cwd=directory,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )

        try:
            first, welcome_a, roster_a = connect_player(port, process, "Alice")
            if roster_a:
                raise AssertionError("The first player should receive an empty roster")

            second, welcome_b, roster_b = connect_player(port, process, "Bob")
            if len(roster_b) != 1 or not roster_b[0].startswith("PLAYER\t"):
                raise AssertionError("The second player should see Alice in the roster")

            # The first player must be notified after Bob joins.
            join = expect_prefix(first, "JOIN\t")
            if "\tBob" not in join:
                raise AssertionError("JOIN message did not contain Bob's nickname")

            # LIST requests must return a complete, self-excluding roster.
            second.sendall(b"LIST\n")
            if receive_line(second) != "PLAYERS_BEGIN":
                raise AssertionError("LIST did not begin with PLAYERS_BEGIN")
            if not expect_prefix(second, "PLAYER\t").endswith("\tAlice"):
                raise AssertionError("LIST did not include Alice")
            if receive_line(second) != "PLAYERS_END":
                raise AssertionError("LIST did not end with PLAYERS_END")

            # Chat relay.
            first.sendall("CHAT\tHello drivers\n".encode("utf-8"))
            chat = expect_prefix(second, "CHAT\t")
            if not chat.endswith("\tHello drivers"):
                raise AssertionError("Chat relay content is incorrect: {!r}".format(chat))

            # The server echoes chat to the sender as well as other players.
            # 服务端也会向发送者回显聊天消息，因此在测试 PING 前先读取回显。
            own_chat = expect_prefix(first, "CHAT\t")
            if not own_chat.endswith("\tHello drivers"):
                raise AssertionError("Sender did not receive its chat echo")

            # Ping/pong token echo.
            first.sendall(b"PING\tintegration-token\n")
            if receive_line(first) != "PONG\tintegration-token":
                raise AssertionError("PING/PONG echo failed")

            # Malformed coordinates must not be broadcast.
            first.sendall(b"POS\tnan\t0\t0\t0\t0\n")
            if receive_line(first) != "ERROR\tinvalid_position":
                raise AssertionError("Invalid position was not rejected")

            # A valid position must be relayed to the other player.
            first.sendall(b"POS\t1.0\t2.0\t3.0\t90\t15\n")
            state = expect_prefix(second, "STATE\t")
            if not state.endswith("\t1.0\t2.0\t3.0\t90\t15"):
                raise AssertionError("Valid position relay is incorrect: {!r}".format(state))

            # The configured player limit must be enforced.
            third = connect_when_ready(port, process)
            third.sendall(b"HELLO\t1\tCharlie\n")
            if receive_line(third) != "ERROR\tserver_full":
                raise AssertionError("The server did not enforce max_players")
            third.close()

            # Graceful leave must notify the remaining player.
            first.sendall(b"BYE\n")
            first.close()
            first = None
            leave = expect_prefix(second, "LEAVE\t")
            if not leave.endswith("\t1"):
                raise AssertionError("LEAVE message did not contain Alice's player ID")

            # An overlong pre-handshake line must be rejected and closed.
            oversized = connect_when_ready(port, process)
            oversized.sendall(b"X" * 4097 + b"\n")
            if oversized.recv(1) != b"":
                raise AssertionError("Overlong protocol line was not closed")
            oversized.close()

            # Unsupported protocol versions must be rejected cleanly.
            invalid_version = connect_when_ready(port, process)
            invalid_version.sendall(b"HELLO\t99\tWrongVersion\n")
            if receive_line(invalid_version) != "ERROR\tprotocol_mismatch":
                raise AssertionError("Unsupported protocol version was not rejected")
            invalid_version.close()

        finally:
            for connection in (first, second):
                if connection is not None:
                    try:
                        connection.sendall(b"BYE\n")
                    except OSError:
                        pass
                    connection.close()

            if process is not None and process.poll() is None:
                process.send_signal(signal.SIGINT)
                try:
                    process.wait(timeout=4.0)
                except subprocess.TimeoutExpired:
                    process.terminate()
                    try:
                        process.wait(timeout=2.0)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()

        if process.returncode not in (0, -signal.SIGINT):
            raise AssertionError("Server exited with code {}".format(process.returncode))


if __name__ == "__main__":
    if len(sys.argv) != 2:
        print("Usage: integration.py PATH_TO_SERVER", file=sys.stderr)
        sys.exit(2)
    binary = os.path.abspath(sys.argv[1])
    run_test(binary)
    print("OETM server integration tests: PASS")
