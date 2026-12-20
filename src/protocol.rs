// Open Euro Truck Multiplayer - Shared Server Protocol Helpers
// 开放欧洲卡车联机 - 服务端协议常量与解析辅助模块
//
// Copyright (C) 2026 Open Euro Truck Multiplayer Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

/// Maximum accepted length of a single incoming line (bytes).
/// 单行协议消息最大字节数。
pub const MAX_LINE: usize = 4096;

/// Protocol version matched with OETM clients.
/// 与客户端匹配的协议版本号。
pub const PROTOCOL_VERSION: &str = "1";

/// Remove tab, CR/LF, and control characters from untrusted text fields.
/// 清理不可信文本字段中的制表符、换行符和控制字符。
pub fn clean(value: &str, max_chars: usize) -> String {
    value
        .chars()
        .filter(|c| *c != '\t' && *c != '\r' && *c != '\n' && !c.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

/// 3D world position and kinematics of a connected truck/driver.
/// 已连接卡车/司机的三维世界坐标与运动状态。
#[derive(Clone, Copy, Debug, Default)]
pub struct TruckState {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub speed: f64,
    pub has_position: bool,
}

impl TruckState {
    /// Compute 3D Euclidean distance to another truck state.
    /// 计算与另一辆卡车状态之间的三维欧氏距离（米）。
    pub fn distance_to(&self, other: &TruckState) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        let dz = self.z - other.z;
        (dx * dx + dy * dy + dz * dz).sqrt()
    }
}
