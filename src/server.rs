// Open Euro Truck Multiplayer - TCP Game Server Core
// 开放欧洲卡车联机 - TCP 联机服务器核心实现
//
// Copyright (C) 2026 Open Euro Truck Multiplayer Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    env,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use crate::{
    config::{self, ServerConfig},
    protocol::{clean, TruckState, MAX_LINE, PROTOCOL_VERSION},
    state::{self, Player, SharedPlayers},
};

/// Handle a single connected client session on its dedicated reader thread.
/// 在独立读取线程中处理单个客户端会话。
fn handle_client(
    stream: TcpStream,
    players: SharedPlayers,
    next_id: Arc<Mutex<u64>>,
    cfg: ServerConfig,
) {
    let peer = stream
        .peer_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| "unknown".into());
    let _ = stream.set_read_timeout(Some(Duration::from_secs(cfg.read_timeout_secs)));
    let _ = stream.set_nodelay(true);

    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let writer = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };

    // Dedicated writer thread prevents slow clients from blocking broadcasts.
    // 独立写入线程避免慢速客户端阻塞服务器广播。
    thread::spawn(move || {
        let mut writer = writer;
        while let Ok(line) = rx.recv() {
            if writeln!(writer, "{}", line).is_err() {
                break;
            }
            let _ = writer.flush();
        }
    });

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || line.len() > MAX_LINE {
        return;
    }

    let fields: Vec<&str> = line
        .trim_end_matches(&['\r', '\n'][..])
        .split('\t')
        .collect();
    if fields.len() != 3 || fields[0] != "HELLO" || fields[1] != PROTOCOL_VERSION {
        let err = if fields.first() == Some(&"HELLO") {
            "ERROR\tprotocol_mismatch"
        } else {
            "ERROR\tunknown_command"
        };
        let _ = tx.send(err.into());
        return;
    }

    let name = clean(fields[2], 32);
    if name.is_empty() {
        let _ = tx.send("ERROR\tinvalid_nickname".into());
        return;
    }

    let id = {
        let mut guard = match next_id.lock() {
            Ok(v) => v,
            Err(_) => return,
        };
        let assigned = *guard;
        *guard += 1;
        assigned
    };

    {
        let mut map = match players.lock() {
            Ok(v) => v,
            Err(_) => return,
        };
        if map.len() >= cfg.max_players {
            let _ = tx.send("ERROR\tserver_full".into());
            return;
        }
        map.insert(
            id,
            Player {
                id,
                name: name.clone(),
                state: TruckState::default(),
                tx: tx.clone(),
            },
        );
    }

    println!("[join] #{} {} from {}", id, name, peer);

    // Protocol contract: WELCOME, then POLICY (mods forbidden, mod manager hidden, convoy disabled),
    // then the initial driver roster.
    // 协议约定：先发送 WELCOME，再下发 POLICY 线上限制策略（禁 MOD、隐藏 MOD 管理器、禁用内置联运），
    // 最后发送初始在线司机列表。
    let _ = tx.send(format!(
        "WELCOME\t{}\t{}\t{}",
        PROTOCOL_VERSION,
        id,
        clean(&cfg.server_name, 64)
    ));
    let _ = tx.send(format!(
        "POLICY\t{}\t{}\t{}",
        if cfg.mods_allowed { 1 } else { 0 },
        if cfg.mod_manager_visible { 1 } else { 0 },
        if cfg.convoy_enabled { 1 } else { 0 }
    ));
    state::send_roster(id, &players, &tx);
    state::broadcast(&players, &format!("JOIN\t{}\t{}", id, name), Some(id));

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(n) if n > MAX_LINE => break,
            Ok(_) => {}
        }

        let msg = line.trim_end_matches(&['\r', '\n'][..]);
        let f: Vec<&str> = msg.split('\t').collect();
        match f.first().copied().unwrap_or("") {
            "LIST" => state::send_roster(id, &players, &tx),
            "NEARBY" => state::send_nearby(id, cfg.proximity_radius, &players, &tx),
            "POLICY_CHECK" if f.len() == 2 => {
                // Reject clients reporting active mods when mods are forbidden online.
                // 线上禁止使用 MOD 时，拒绝报告已启用 MOD 的客户端。
                if !cfg.mods_allowed && f[1] != "0" {
                    let _ = tx.send("ERROR\tmods_forbidden_online".into());
                    println!("[kick] #{} {} rejected: mods forbidden online", id, name);
                    break;
                }
            }
            "PING" if f.len() == 2 => {
                let _ = tx.send(format!("PONG\t{}", clean(f[1], 128)));
            }
            "CHAT" if f.len() == 2 => {
                let body = clean(f[1], 512);
                if !body.is_empty() {
                    println!("[chat] #{} {}: {}", id, name, body);
                    state::broadcast(
                        &players,
                        &format!("CHAT\t{}\t{}\t{}", id, name, body),
                        None,
                    );
                }
            }
            "POS" if f.len() == 6 => {
                let parsed: Option<Vec<f64>> = f[1..]
                    .iter()
                    .map(|v| v.parse::<f64>().ok().filter(|n| n.is_finite()))
                    .collect();
                if let Some(vals) = parsed {
                    let new_state = TruckState {
                        x: vals[0],
                        y: vals[1],
                        z: vals[2],
                        yaw: vals[3],
                        speed: vals[4],
                        has_position: true,
                    };
                    if let Ok(mut map) = players.lock() {
                        if let Some(player) = map.get_mut(&id) {
                            player.state = new_state;
                        }
                    }
                    state::broadcast(
                        &players,
                        &format!("STATE\t{}\t{}", id, f[1..].join("\t")),
                        Some(id),
                    );
                } else {
                    let _ = tx.send("ERROR\tinvalid_position".into());
                }
            }
            "BYE" => break,
            _ => {
                let _ = tx.send("ERROR\tunknown_command".into());
            }
        }
    }

    if let Ok(mut map) = players.lock() {
        map.remove(&id);
    }
    println!("[leave] #{} {}", id, name);
    state::broadcast(&players, &format!("LEAVE\t{}", id), Some(id));
}

/// Start the OETM TCP server and accept incoming connections indefinitely.
/// 启动 OETM TCP 联机服务器并持续接受客户端连接。
pub fn run() {
    let exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    let root = exe.parent().unwrap_or_else(|| Path::new("."));
    let Some(cfg) = config::load(root) else {
        return;
    };

    let bind_addr = format!("{}:{}", cfg.host, cfg.port);
    let listener = TcpListener::bind(&bind_addr).expect("failed to bind server socket");
    println!(
        "[ready] {} listening on {} (max_players={}, radius={}m)",
        cfg.server_name, bind_addr, cfg.max_players, cfg.proximity_radius
    );
    println!(
        "[policy] mods_allowed={}, mod_manager_visible={}, convoy_enabled={}",
        cfg.mods_allowed, cfg.mod_manager_visible, cfg.convoy_enabled
    );

    let players = state::new_shared_players();
    let next_id = Arc::new(Mutex::new(1u64));

    for connection in listener.incoming() {
        if let Ok(stream) = connection {
            let players_ref = Arc::clone(&players);
            let next_id_ref = Arc::clone(&next_id);
            let cfg_clone = cfg.clone();
            thread::spawn(move || handle_client(stream, players_ref, next_id_ref, cfg_clone));
        }
    }
}
