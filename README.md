# Open Euro Truck Multiplayer — Server

**Language / 语言:** English | [简体中文](#简体中文)

A small, portable, headless multiplayer server for the Open Euro Truck Multiplayer project.

这是 Open Euro Truck Multiplayer 的轻量级、便携式、无 GUI 多人游戏服务端。

## Project goals / 项目目标

- C++17 with the GNU Make build system. **CMake is not used.**
- Windows and Linux builds; the source is kept portable for other POSIX systems.
- No GUI, database, game installation, Qt, or third-party runtime dependency.
- Runtime configuration and generated data stay beside the executable.
- A documented, line-based TCP protocol shared with the client project.
- English and Simplified Chinese comments and contributor documentation.

## Build / 编译

Requirements: a C++17 compiler and GNU Make.

```sh
make
make check
make package
```

The executable is written to `build/oetm-server` (or `build/oetm-server.exe`).

On Windows, use a MinGW-w64 toolchain with GNU Make. No administrator privileges are required.

## Run / 运行

```sh
./build/oetm-server
```

On first launch the server creates `config/server.ini` and `data/server.log` beside the executable. You can also pass command-line options:

```sh
./oetm-server --host 0.0.0.0 --port 27015 --name "My OETM Server"
./oetm-server --help
```

The default TCP port is **27015**. The server accepts at most `max_players + 8` simultaneous worker connections (including clients that have not finished their handshake); incomplete handshakes time out after 15 seconds. Ctrl+C stops the listener and closes active connections. Configure your firewall/router yourself when accepting connections from the Internet.

`make check` runs a local TCP integration test on POSIX systems. The test covers handshake, roster, JOIN/LEAVE, chat echo, PING/PONG, position validation, player limits, and oversized protocol lines. Windows CI performs the MinGW build and command-line smoke test.

## Current scope / 当前范围

This first foundation release provides TCP connection handling, player registration, player lists, chat relay, ping/pong, and a documented position-state message for later game integration. It does **not** yet inject remote vehicles into ETS2 1.30.x; that requires a separate client-side game integration milestone.

当前基础版本实现 TCP 连接、玩家注册、玩家列表、聊天转发、延迟探测，以及为后续游戏集成预留的位置状态消息。它**尚未**将其他玩家车辆注入 ETS2 1.30.x；该功能需要独立的客户端游戏接口研究。

## Repository layout / 目录结构

- `src/main.cpp` — server and portable socket layer / 服务端与跨平台套接字层
- `config/server.ini.example` — example configuration / 配置示例
- `docs/PROTOCOL.md` — client/server protocol / 客户端与服务端协议
- `Makefile` — GNU Make build / GNU Make 构建文件

## Collaboration / 协作

Read [CONTRIBUTING.md](CONTRIBUTING.md) before submitting changes. Keep code small, document protocol changes, and use bilingual comments for public interfaces and non-obvious behavior.

提交代码前请阅读 [CONTRIBUTING.md](CONTRIBUTING.md)。保持实现简洁；修改协议时同步更新文档；公共接口和不直观的逻辑应提供中英文注释。

## License / 许可证

GNU General Public License version 3 or later. See [COPYING](COPYING).

## Related repository / 关联仓库

- Client: [OpenEuroTruckMultiplayer-Client](https://github.com/aaayQwQ/OpenEuroTruckMultiplayer-Client)
