//! Open Euro Truck Multiplayer server.
//! OETM 服务端：轻量 TCP 多人会话与协议转发实现。

use std::{
    collections::HashMap,
    env, fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const MAX_LINE: usize = 4096;
const PROTOCOL_VERSION: &str = "1";

#[derive(Clone)]
struct Player {
    id: u64,
    name: String,
    tx: std::sync::mpsc::Sender<String>,
}

type Shared = Arc<Mutex<HashMap<u64, Player>>>;

fn clean(value: &str, max: usize) -> String {
    value.chars()
        .filter(|c| *c != '\t' && *c != '\r' && *c != '\n' && !c.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}

fn broadcast(players: &Shared, line: &str, except: Option<u64>) {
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
            for id in dead { map.remove(&id); }
        }
    }
}

fn send_roster(id: u64, players: &Shared, tx: &std::sync::mpsc::Sender<String>) {
    let _ = tx.send("PLAYERS_BEGIN".into());
    // Snapshot under the lock, then send after unlocking to avoid recursive locking.
    // 先在锁内复制快照，再释放锁发送，避免重复获取同一把锁造成死锁。
    let snapshot = players.lock().map(|map| {
        map.values()
            .filter(|player| player.id != id)
            .map(|player| (player.id, player.name.clone()))
            .collect::<Vec<_>>()
    }).unwrap_or_default();
    for (player_id, player_name) in snapshot {
        let _ = tx.send(format!("PLAYER\t{}\t{}", player_id, player_name));
    }
    let _ = tx.send("PLAYERS_END".into());
}

fn handle(mut stream: TcpStream, players: Shared, next_id: Arc<Mutex<u64>>, max_players: usize, server_name: String) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let writer = match stream.try_clone() { Ok(s) => s, Err(_) => return };
    thread::spawn(move || {
        let mut writer = writer;
        while let Ok(line) = rx.recv() {
            if writeln!(writer, "{}", line).is_err() { break; }
            let _ = writer.flush();
        }
    });

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || line.len() > MAX_LINE { return; }
    let fields: Vec<&str> = line.trim_end_matches(&['\r', '\n'][..]).split('\t').collect();
    if fields.len() != 3 || fields[0] != "HELLO" || fields[1] != PROTOCOL_VERSION {
        let _ = tx.send(if fields.get(0) == Some(&"HELLO") { "ERROR\tprotocol_mismatch".into() } else { "ERROR\tunknown_command".into() });
        return;
    }
    let name = clean(fields[2], 32);
    if name.is_empty() { let _ = tx.send("ERROR\tinvalid_nickname".into()); return; }

    let id = {
        let mut n = match next_id.lock() { Ok(v) => v, Err(_) => return };
        let id = *n; *n += 1; id
    };
    {
        let mut map = match players.lock() { Ok(v) => v, Err(_) => return };
        if map.len() >= max_players {
            let _ = tx.send("ERROR\tserver_full".into());
            return;
        }
        map.insert(id, Player { id, name: name.clone(), tx: tx.clone() });
    }
    // The protocol requires WELCOME before the initial roster.
    // 协议要求先发送 WELCOME，再发送初始玩家列表。
    let _ = tx.send(format!("WELCOME\t1\t{}\t{}", id, clean(&server_name, 64)));
    send_roster(id, &players, &tx);
    broadcast(&players, &format!("JOIN\t{}\t{}", id, name), Some(id));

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
            "LIST" => send_roster(id, &players, &tx),
            "PING" if f.len() == 2 => { let _ = tx.send(format!("PONG\t{}", clean(f[1], 128))); }
            "CHAT" if f.len() == 2 => {
                let body = clean(f[1], 512);
                if !body.is_empty() { broadcast(&players, &format!("CHAT\t{}\t{}\t{}", id, name, body), None); }
            }
            "POS" if f.len() == 6 => {
                let valid = f[1..].iter().all(|v| v.parse::<f64>().map(|n| n.is_finite()).unwrap_or(false));
                if valid { broadcast(&players, &format!("STATE\t{}\t{}", id, f[1..].join("\t")), Some(id)); }
                else { let _ = tx.send("ERROR\tinvalid_position".into()); }
            }
            "BYE" => break,
            _ => { let _ = tx.send("ERROR\tunknown_command".into()); }
        }
    }
    if let Ok(mut map) = players.lock() { map.remove(&id); }
    broadcast(&players, &format!("LEAVE\t{}", id), Some(id));
}

pub fn run() {
    let exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    let root = exe.parent().unwrap_or_else(|| std::path::Path::new("."));
    let config_dir = root.join("config");
    let data_dir = root.join("data");
    let _ = fs::create_dir_all(&config_dir);
    let _ = fs::create_dir_all(&data_dir);

    let mut host = "0.0.0.0".to_string();
    let mut port = 27015u16;
    let mut name = "Open Euro Truck Multiplayer".to_string();
    let mut max_players = 64usize;
    let config = config_dir.join("server.ini");
    if !config.exists() {
        let _ = fs::write(&config, "host=0.0.0.0\nport=27015\nserver_name=Open Euro Truck Multiplayer\nmax_players=64\n");
    }
    if let Ok(contents) = fs::read_to_string(&config) {
        for row in contents.lines() {
            if let Some((k, v)) = row.split_once('=') {
                match k.trim() {
                    "host" => host = v.trim().to_string(),
                    "port" => port = v.trim().parse().unwrap_or(port),
                    "server_name" => name = v.trim().to_string(),
                    "max_players" => max_players = v.trim().parse().unwrap_or(max_players),
                    _ => {}
                }
            }
        }
    }
    let args: Vec<String> = env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => { println!("OETM server\n--host IPv4 --port PORT --name NAME"); return; }
            "--host" if i + 1 < args.len() => { i += 1; host = args[i].clone(); }
            "--port" if i + 1 < args.len() => { i += 1; port = args[i].parse().unwrap_or(port); }
            "--name" if i + 1 < args.len() => { i += 1; name = args[i].clone(); }
            _ => {}
        }
        i += 1;
    }
    let listener = TcpListener::bind(format!("{}:{}", host, port)).expect("bind failed");
    println!("[ready] {} listening on {}:{}", name, host, port);
    let players: Shared = Arc::new(Mutex::new(HashMap::new()));
    let next_id = Arc::new(Mutex::new(1u64));
    for connection in listener.incoming() {
        if let Ok(stream) = connection {
            let p = Arc::clone(&players);
            let n = Arc::clone(&next_id);
            let server_name = name.clone();
            thread::spawn(move || handle(stream, p, n, max_players, server_name));
        }
    }
}
