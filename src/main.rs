// Open Euro Truck Multiplayer - Server Entry Point
// 开放欧洲卡车联机 - 服务端程序入口
//
// Copyright (C) 2026 Open Euro Truck Multiplayer Contributors
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
// 本程序是自由软件：您可以根据自由软件基金会发布的 GNU 通用公共许可证
// 第 3 版或（由您选择）任何更高版本的条款重新分发和/或修改它。

mod config;
mod protocol;
mod server;
mod state;

fn main() {
    server::run();
}
