// Open Euro Truck Multiplayer - Connected Drivers State Registry
// 开放欧洲卡车联机 - 在线司机状态注册表与附近玩家过滤
//
// Copyright (C) 2026 Open Euro Truck Multiplayer Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    collections::HashMap,
    sync::{mpsc::Sender, Arc, Mutex},
};

use crate::protocol::TruckState;

/// Connected driver record held in server memory.
/// 保存在服务端内存中的在线司机记录。
#[derive(Clone)]
pub struct Player {
    pub id: u64,
    pub name: String,
    pub state: TruckState,
    pub tx: Sender<String>,
}

/// Thread-safe shared player registry.
/// 线程安全的共享玩家状态表。
pub type SharedPlayers = Arc<Mutex<HashMap<u64, Player>>>;

/// Create a new empty shared player registry.
/// 创建一个空的共享玩家状态表。
pub fn new_shared_players() -> SharedPlayers {
    Arc::new(Mutex::new(HashMap::new()))
}

/// Broadcast a protocol line to all players except an optional excluded ID.
/// 向所有在线玩家广播协议行，可选排除指定玩家 ID。
/// Dead senders are pruned after releasing the lock to avoid deadlocks.
pub fn broadcast(players: &SharedPlayers, line: &str, except: Option<u64>) {
    let mut dead = Vec::new();
    if let Ok(map) = players.lock() {
        for (id, player) in map.iter() {
            if Some(*id) != except && player.tx.send(line.to_string()).is_err() {
                dead.push(*id);
            }
        }
    }
    if !dead.is_empty() {
        if let Ok(mut map) = players.lock() {
            for id in dead {
                map.remove(&id);
            }
        }
    }
}

/// Send the full player roster (excluding the requester) using snapshot-then-send.
/// 使用“锁内快照、锁外发送”的方式发送当前在线司机列表（排除请求者自身）。
pub fn send_roster(id: u64, players: &SharedPlayers, tx: &Sender<String>) {
    let _ = tx.send("PLAYERS_BEGIN".into());
    let snapshot = players
        .lock()
        .map(|map| {
            map.values()
                .filter(|player| player.id != id)
                .map(|player| (player.id, player.name.clone(), player.state))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    for (player_id, player_name, state) in snapshot {
        let _ = tx.send(format!("PLAYER\t{}\t{}", player_id, player_name));
        if state.has_position {
            let _ = tx.send(format!(
                "STATE\t{}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}",
                player_id, state.x, state.y, state.z, state.yaw, state.speed
            ));
        }
    }
    let _ = tx.send("PLAYERS_END".into());
}

/// Send drivers within `radius` meters of the requester (TruckersMP-style proximity list).
/// 发送距离请求者 `radius` 米范围内的附近司机（参考 TruckersMP 附近列表机制）。
pub fn send_nearby(id: u64, radius: f64, players: &SharedPlayers, tx: &Sender<String>) {
    let _ = tx.send("PLAYERS_BEGIN".into());
    let snapshot = players
        .lock()
        .map(|map| {
            let origin = map.get(&id).map(|p| p.state).unwrap_or_default();
            map.values()
                .filter(|player| player.id != id)
                .filter(|player| {
                    !origin.has_position
                        || !player.state.has_position
                        || origin.distance_to(&player.state) <= radius
                })
                .map(|player| (player.id, player.name.clone(), player.state))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    for (player_id, player_name, state) in snapshot {
        let _ = tx.send(format!("PLAYER\t{}\t{}", player_id, player_name));
        if state.has_position {
            let _ = tx.send(format!(
                "STATE\t{}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}",
                player_id, state.x, state.y, state.z, state.yaw, state.speed
            ));
        }
    }
    let _ = tx.send("PLAYERS_END".into());
}
