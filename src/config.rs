// Open Euro Truck Multiplayer - Server Configuration & CLI Parser
// 开放欧洲卡车联机 - 服务端配置与命令行参数解析
//
// Copyright (C) 2026 Open Euro Truck Multiplayer Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{env, fs, path::Path};

/// Runtime server configuration loaded from `config/server.ini` and CLI flags.
/// 从 `config/server.ini` 及命令行参数加载的服务端运行时配置。
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// Listening IPv4/IPv6 bind address / 监听地址（支持自定义 IP）
    pub host: String,
    /// Listening TCP port / 监听端口号
    pub port: u16,
    /// Public server name shown in WELCOME / 服务器名称
    pub server_name: String,
    /// Maximum concurrent drivers / 最大同时在线司机数
    pub max_players: usize,
    /// Radius (meters) used for nearby-driver filtering / 附近司机查询半径（米）
    pub proximity_radius: f64,
    /// Read timeout (seconds) for idle/dead sockets / 空闲连接读超时（秒）
    pub read_timeout_secs: u64,
    /// Whether third-party mods are permitted online (default: false).
    /// 是否允许线上使用第三方 MOD（默认禁止：false）。
    pub mods_allowed: bool,
    /// Whether the Mod Manager entry is visible to clients (default: false).
    /// 是否允许客户端显示 MOD 管理器（默认隐藏：false）。
    pub mod_manager_visible: bool,
    /// Whether SCS built-in Convoy is enabled (default: false).
    /// 是否启用游戏内置 SCS 联运（默认禁用：false）。
    pub convoy_enabled: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".into(),
            port: 27015,
            server_name: "Open Euro Truck Multiplayer".into(),
            max_players: 64,
            proximity_radius: 500.0,
            read_timeout_secs: 20,
            mods_allowed: false,
            mod_manager_visible: false,
            convoy_enabled: false,
        }
    }
}

/// Load `config/server.ini` beside the executable (creating a default if missing)
/// and apply CLI overrides.
/// 从可执行文件旁的 `config/server.ini` 读取配置（不存在则自动创建默认配置），
/// 并应用命令行参数覆盖。 Returns `None` if `--help` / `-h` was requested.
pub fn load(root: &Path) -> Option<ServerConfig> {
    let config_dir = root.join("config");
    let data_dir = root.join("data");
    let _ = fs::create_dir_all(&config_dir);
    let _ = fs::create_dir_all(&data_dir);

    let mut cfg = ServerConfig::default();
    let config_path = config_dir.join("server.ini");

    if !config_path.exists() {
        let template = "\
host=0.0.0.0
port=27015
server_name=Open Euro Truck Multiplayer
max_players=64
proximity_radius=500
read_timeout_secs=20
mods_allowed=false
mod_manager_visible=false
convoy_enabled=false
";
        let _ = fs::write(&config_path, template);
    }

    if let Ok(contents) = fs::read_to_string(&config_path) {
        for row in contents.lines() {
            let trimmed = row.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                let value = v.trim();
                match k.trim() {
                    "host" => cfg.host = value.to_string(),
                    "port" => cfg.port = value.parse().unwrap_or(cfg.port),
                    "server_name" => cfg.server_name = value.to_string(),
                    "max_players" => cfg.max_players = value.parse().unwrap_or(cfg.max_players),
                    "proximity_radius" => {
                        cfg.proximity_radius = value.parse().unwrap_or(cfg.proximity_radius)
                    }
                    "read_timeout_secs" => {
                        cfg.read_timeout_secs = value.parse().unwrap_or(cfg.read_timeout_secs)
                    }
                    "mods_allowed" => cfg.mods_allowed = value.eq_ignore_ascii_case("true") || value == "1",
                    "mod_manager_visible" => {
                        cfg.mod_manager_visible = value.eq_ignore_ascii_case("true") || value == "1"
                    }
                    "convoy_enabled" => {
                        cfg.convoy_enabled = value.eq_ignore_ascii_case("true") || value == "1"
                    }
                    _ => {}
                }
            }
        }
    }

    let args: Vec<String> = env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!(
                    "Open Euro Truck Multiplayer Server\n\
                     Usage: oetm-server [OPTIONS]\n\
                     \n\
                     Options:\n\
                       --host <IP>             Bind IP address (default: {})\n\
                       --port <PORT>           Bind TCP port (default: {})\n\
                       --name <NAME>           Server display name\n\
                       --max-players <COUNT>   Max concurrent drivers (default: {})\n\
                       --radius <METERS>       Nearby driver radius (default: {})\n\
                       --allow-mods            Allow third-party mods (default: forbidden)\n\
                       -h, --help              Show this help message",
                    cfg.host, cfg.port, cfg.max_players, cfg.proximity_radius
                );
                return None;
            }
            "--host" if i + 1 < args.len() => {
                i += 1;
                cfg.host = args[i].clone();
            }
            "--port" if i + 1 < args.len() => {
                i += 1;
                cfg.port = args[i].parse().unwrap_or(cfg.port);
            }
            "--name" if i + 1 < args.len() => {
                i += 1;
                cfg.server_name = args[i].clone();
            }
            "--max-players" if i + 1 < args.len() => {
                i += 1;
                cfg.max_players = args[i].parse().unwrap_or(cfg.max_players);
            }
            "--radius" if i + 1 < args.len() => {
                i += 1;
                cfg.proximity_radius = args[i].parse().unwrap_or(cfg.proximity_radius);
            }
            "--allow-mods" => {
                cfg.mods_allowed = true;
            }
            _ => {}
        }
        i += 1;
    }

    Some(cfg)
}
