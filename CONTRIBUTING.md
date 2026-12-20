# Contributing / 参与协作

Thank you for helping with Open Euro Truck Multiplayer Server.

感谢参与 Open Euro Truck Multiplayer 服务端开发。

## Core rules / 基本规则

1. Keep the server headless. Do not add Qt or GUI dependencies here.
2. Use C++17 and the GNU Make build system. Do not add CMake files.
3. Keep runtime configuration, logs, and generated files beside the executable.
4. Public functions and non-obvious code paths need English and Simplified Chinese comments.
5. Update `docs/PROTOCOL.md` whenever a network message changes.
6. Keep the implementation small and avoid dependencies unless they solve a demonstrated problem.

## Build and test / 构建与测试

```sh
make clean
make
make check
```

Use a C++17 compiler and GNU Make. On Windows, use MinGW-w64.
