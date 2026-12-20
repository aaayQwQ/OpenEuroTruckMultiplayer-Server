# OETM TCP Protocol v1 / TCP 协议 v1

This document is the shared contract between the Client and Server repositories.
本文档是客户端与服务端仓库共同遵守的协议约定。

## Transport / 传输层

- TCP stream, UTF-8 text, one message per line.
- Each message ends with LF (\n). Receivers should also tolerate CRLF.
- Fields are separated by TAB (\t).
- Protocol version: `1`.
- Maximum accepted line length: 4096 bytes.
- The server caps simultaneous worker connections at `max_players + 8`; a client must finish its first `HELLO` within 15 seconds.
- A field must not contain TAB, CR, or LF. Chat clients should replace line breaks before sending.

TCP 字节流，UTF-8 编码，每行一条消息；字段使用制表符分隔。协议版本为 1，单行最大 4096 字节。

## Client to server / 客户端到服务端

| Message | Meaning |
|---|---|
| `HELLO<TAB>1<TAB>nickname` | First message; join the server / 首条消息，加入服务器 |
| `LIST` | Request the current player list / 请求玩家列表 |
| `CHAT<TAB>message` | Send a chat message / 发送聊天消息 |
| `PING<TAB>token` | Latency probe / 延迟探测 |
| `POS<TAB>x<TAB>y<TAB>z<TAB>yaw<TAB>speed` | Relay local vehicle state / 转发本地车辆状态 |
| `BYE` | Leave gracefully / 正常离开 |

## Server to client / 服务端到客户端

| Message | Meaning |
|---|---|
| `WELCOME<TAB>1<TAB>player_id<TAB>server_name` | Accepted connection / 连接成功 |
| `PLAYERS_BEGIN` | Player-list start / 列表开始 |
| `PLAYER<TAB>id<TAB>nickname` | One player / 单个玩家 |
| `PLAYERS_END` | Player-list end / 列表结束 |
| `JOIN<TAB>id<TAB>nickname` | Player joined / 玩家加入 |
| `LEAVE<TAB>id` | Player left / 玩家离开 |
| `CHAT<TAB>id<TAB>nickname<TAB>message` | Chat broadcast / 聊天广播 |
| `PONG<TAB>token` | Ping response / 延迟响应 |
| `STATE<TAB>id<TAB>x<TAB>y<TAB>z<TAB>yaw<TAB>speed` | Relayed vehicle state / 转发车辆状态 |
| `ERROR<TAB>code` | Rejection or error / 拒绝或错误 |

Known error codes: `protocol_mismatch`, `server_full`, `invalid_position`, `unknown_command`.

已定义的错误码：协议不匹配、服务器已满、车辆位置无效、未知命令。

## Position validation / 位置数据校验

A `POS` message must contain exactly five numeric values after the command:
`x`, `y`, `z`, `yaw`, and `speed`. Values must be finite numbers and within conservative sanity limits. Invalid packets receive `ERROR<TAB>invalid_position` and are not relayed.

`POS` 命令后必须恰好包含五个数值字段：坐标 x/y/z、朝向 yaw 和速度 speed。数值必须有限且在合理范围内；无效数据会被拒绝，不会转发。

## Security and authority / 安全与权威

This initial protocol is intended for community-hosted test servers. It has no account authentication, encryption, anti-cheat, or server-side vehicle simulation yet. Do not expose an untrusted public server without adding those protections.

当前协议用于社区自建测试服务器，尚无账号认证、加密、反作弊或服务端车辆模拟。未增加这些保护前，不建议将其用于不可信的公开环境。
