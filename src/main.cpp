/*
 * Open Euro Truck Multiplayer — Server
 * Copyright (C) Open Euro Truck Multiplayer contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * 本文件实现无 GUI 的跨平台 TCP 服务端。
 * This file implements the cross-platform, headless TCP server.
 */

#include <algorithm>
#include <atomic>
#include <cerrno>
#include <cmath>
#include <csignal>
#include <condition_variable>
#include <chrono>
#include <cstdint>
#include <cstdlib>
#include <exception>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <limits.h>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#ifdef _WIN32
#  define WIN32_LEAN_AND_MEAN
#  include <winsock2.h>
#  include <ws2tcpip.h>
#  include <windows.h>
#else
#  include <arpa/inet.h>
#  include <netinet/in.h>
#  include <sys/select.h>
#  include <sys/socket.h>
#  include <unistd.h>
#endif

namespace
{
#ifdef _WIN32
using Socket = SOCKET;
constexpr Socket invalid_socket = INVALID_SOCKET;
#else
using Socket = int;
constexpr Socket invalid_socket = -1;
#endif

constexpr int protocol_version = 1;
constexpr std::size_t maximum_line_size = 4096;
constexpr std::size_t maximum_chat_size = 500;
constexpr std::size_t maximum_nickname_size = 32;

struct Config
{
  std::string host = "0.0.0.0";
  unsigned short port = 27015;
  std::string name = "Open Euro Truck Multiplayer";
  int maximum_players = 64;
};

struct Client
{
  Socket socket = invalid_socket;
  std::uint32_t id = 0;
  std::string name;
  std::mutex send_mutex;
  std::atomic<bool> active{true};
  std::atomic<bool> socket_closed{false};
};

std::mutex clients_mutex;
std::mutex log_mutex;
std::vector<std::shared_ptr<Client>> clients;
std::vector<std::shared_ptr<Client>> all_connections;
std::ofstream log_file;
std::atomic<std::uint32_t> next_player_id{1};
std::atomic<bool> server_running{true};
std::atomic<unsigned int> active_workers{0};
std::mutex worker_mutex;
std::condition_variable worker_condition;
Config server_config;

void close_socket(Socket socket)
{
  if (socket == invalid_socket)
    return;
#ifdef _WIN32
  closesocket(socket);
#else
  ::close(socket);
#endif
}

bool socket_call_interrupted()
{
#ifdef _WIN32
  return WSAGetLastError() == WSAEINTR;
#else
  return errno == EINTR;
#endif
}

void close_client_socket(const std::shared_ptr<Client> &client)
{
  if (!client)
    return;

  // Stop new sends, then shutdown first to interrupt a sender blocked by a
  // non-reading peer. Only the winning closer may close the native handle.
  // 禁止新发送后先 shutdown，打断不读取数据的客户端造成的阻塞发送。
  client->active.store(false);
  if (client->socket_closed.exchange(true))
    return;

  const Socket socket = client->socket;
  if (socket != invalid_socket)
    {
#ifdef _WIN32
      ::shutdown(socket, SD_BOTH);
#else
      ::shutdown(socket, SHUT_RDWR);
#endif
    }

  std::lock_guard<std::mutex> lock(client->send_mutex);
  if (client->socket != invalid_socket)
    {
      close_socket(client->socket);
      client->socket = invalid_socket;
    }
}

void handle_signal(int)
{
  server_running.store(false);
}

void set_receive_timeout(Socket socket, unsigned int milliseconds)
{
#ifdef _WIN32
  const DWORD timeout = milliseconds;
  setsockopt(socket, SOL_SOCKET, SO_RCVTIMEO,
             reinterpret_cast<const char *>(&timeout), sizeof(timeout));
#else
  timeval timeout{};
  timeout.tv_sec = static_cast<time_t>(milliseconds / 1000);
  timeout.tv_usec = static_cast<suseconds_t>((milliseconds % 1000) * 1000);
  setsockopt(socket, SOL_SOCKET, SO_RCVTIMEO, &timeout, sizeof(timeout));
#endif
}

void set_send_timeout(Socket socket, unsigned int milliseconds)
{
#ifdef _WIN32
  const DWORD timeout = milliseconds;
  setsockopt(socket, SOL_SOCKET, SO_SNDTIMEO,
             reinterpret_cast<const char *>(&timeout), sizeof(timeout));
#else
  timeval timeout{};
  timeout.tv_sec = static_cast<time_t>(milliseconds / 1000);
  timeout.tv_usec = static_cast<suseconds_t>((milliseconds % 1000) * 1000);
  setsockopt(socket, SOL_SOCKET, SO_SNDTIMEO, &timeout, sizeof(timeout));
#endif
}

std::string trim(std::string value)
{
  const auto first = value.find_first_not_of(" \t\r\n");
  if (first == std::string::npos)
    return {};
  const auto last = value.find_last_not_of(" \t\r\n");
  return value.substr(first, last - first + 1);
}

void truncate_utf8(std::string &value, std::size_t maximum)
{
  if (value.size() <= maximum)
    return;

  std::size_t cut = maximum;
  while (cut > 0
         && (static_cast<unsigned char>(value[cut]) & 0xC0U) == 0x80U)
    --cut;

  if (cut > 0)
    {
      const unsigned char lead = static_cast<unsigned char>(value[cut - 1]);
      std::size_t expected = 1;
      if ((lead & 0xE0U) == 0xC0U)
        expected = 2;
      else if ((lead & 0xF0U) == 0xE0U)
        expected = 3;
      else if ((lead & 0xF8U) == 0xF0U)
        expected = 4;

      if (maximum - (cut - 1) < expected)
        --cut;
    }

  value.resize(cut);
}

std::string clean_field(std::string value, std::size_t maximum)
{
  // Protocol fields must never contain line breaks or tab separators.
  // 协议字段不能包含换行符或制表符，以免破坏消息边界。
  for (char &character : value)
    if (character == '\t' || character == '\r' || character == '\n')
      character = ' ';

  truncate_utf8(value, maximum);
  return value;
}

void log(const std::string &message)
{
  std::lock_guard<std::mutex> lock(log_mutex);
  std::cout << message << std::endl;
  if (log_file.is_open())
    log_file << message << std::endl;
}

bool load_config(const std::filesystem::path &path, Config &config)
{
  std::ifstream input(path);
  if (!input)
    return false;

  std::string line;
  while (std::getline(input, line))
    {
      line = trim(line);
      if (line.empty() || line[0] == '#' || line[0] == ';')
        continue;

      const auto separator = line.find('=');
      if (separator == std::string::npos)
        continue;

      const std::string key = trim(line.substr(0, separator));
      const std::string value = trim(line.substr(separator + 1));

      if (key == "host")
        config.host = value;
      else if (key == "port")
        {
          try
            {
              const int parsed = std::stoi(value);
              if (parsed >= 1 && parsed <= 65535)
                config.port = static_cast<unsigned short>(parsed);
            }
          catch (...) {}
        }
      else if (key == "server_name")
        config.name = clean_field(value, 64);
      else if (key == "max_players")
        {
          try
            {
              const int parsed = std::stoi(value);
              if (parsed >= 1 && parsed <= 512)
                config.maximum_players = parsed;
            }
          catch (...) {}
        }
    }

  if (config.name.empty())
    config.name = "Open Euro Truck Multiplayer";
  return true;
}

bool write_default_config(const std::filesystem::path &path)
{
  if (!path.parent_path().empty())
    std::filesystem::create_directories(path.parent_path());

  std::ofstream output(path);
  if (!output)
    return false;

  output << "# Open Euro Truck Multiplayer Server configuration\n"
         << "# 服务端配置文件；修改后重启服务端生效。\n"
         << "host=0.0.0.0\n"
         << "port=27015\n"
         << "server_name=Open Euro Truck Multiplayer\n"
         << "max_players=64\n";
  return output.good();
}

bool send_bytes_locked(const std::shared_ptr<Client> &client,
                       const std::string &packet)
{
  // Caller must hold client->send_mutex.
  // 调用者必须已经持有 client->send_mutex。
  if (!client->active.load() || client->socket_closed.load()
      || client->socket == invalid_socket)
    return false;

  std::size_t sent = 0;
  while (sent < packet.size())
    {
#ifdef _WIN32
      const int result = ::send(client->socket, packet.data() + sent,
                                static_cast<int>(packet.size() - sent), 0);
#else
      const auto result = ::send(client->socket, packet.data() + sent,
                                 packet.size() - sent, MSG_NOSIGNAL);
#endif
      if (result < 0 && socket_call_interrupted())
        continue;
      if (result <= 0)
        return false;
      sent += static_cast<std::size_t>(result);
    }
  return true;
}

bool send_line(const std::shared_ptr<Client> &client, const std::string &line)
{
  if (!client)
    return false;

  std::lock_guard<std::mutex> lock(client->send_mutex);
  return send_bytes_locked(client, line + "\n");
}

bool read_line(Socket socket, std::string &pending, std::string &line)
{
  for (;;)
    {
      const auto newline = pending.find('\n');
      if (newline != std::string::npos)
        {
          // Check the line itself, not the entire receive buffer: a buffer can
          // contain several short messages after one recv() call.
          // 检查单行长度，而不是整个缓冲区；一次 recv 可能读入多条短消息。
          if (newline > maximum_line_size)
            return false;

          line = pending.substr(0, newline);
          pending.erase(0, newline + 1);
          if (!line.empty() && line.back() == '\r')
            line.pop_back();
          return true;
        }

      if (pending.size() > maximum_line_size)
        return false;

      char buffer[1024];
#ifdef _WIN32
      const int received = ::recv(socket, buffer, sizeof(buffer), 0);
#else
      const auto received = ::recv(socket, buffer, sizeof(buffer), 0);
#endif
      if (received < 0 && socket_call_interrupted())
        continue;
      if (received <= 0)
        return false;
      pending.append(buffer, static_cast<std::size_t>(received));
    }
}

std::vector<std::string> split_tabs(const std::string &line)
{
  std::vector<std::string> fields;
  std::size_t start = 0;
  for (;;)
    {
      const auto tab = line.find('\t', start);
      if (tab == std::string::npos)
        {
          fields.push_back(line.substr(start));
          break;
        }
      fields.push_back(line.substr(start, tab - start));
      start = tab + 1;
    }
  return fields;
}

bool parse_position_value(const std::string &field, float maximum,
                          float &result)
{
  if (field.empty())
    return false;

  char *end = nullptr;
  errno = 0;
  const float parsed = std::strtof(field.c_str(), &end);
  if (errno == ERANGE || end == field.c_str() || *end != '\0'
      || !std::isfinite(parsed) || std::fabs(parsed) > maximum)
    return false;

  result = parsed;
  return true;
}

bool valid_position_message(const std::vector<std::string> &fields)
{
  if (fields.size() != 6 || fields[0] != "POS")
    return false;

  float x = 0.0F;
  float y = 0.0F;
  float z = 0.0F;
  float yaw = 0.0F;
  float speed = 0.0F;

  // Reject NaN, infinity, trailing junk, and implausible values before relay.
  // 转发前拒绝 NaN、无穷大、尾随字符和明显异常的坐标/速度。
  return parse_position_value(fields[1], 50000000.0F, x)
      && parse_position_value(fields[2], 50000000.0F, y)
      && parse_position_value(fields[3], 50000000.0F, z)
      && parse_position_value(fields[4], 360000.0F, yaw)
      && parse_position_value(fields[5], 200.0F, speed)
      && speed >= -200.0F;
}

std::vector<std::shared_ptr<Client>> client_snapshot()
{
  std::lock_guard<std::mutex> lock(clients_mutex);
  return clients;
}

std::vector<std::shared_ptr<Client>> all_connection_snapshot()
{
  std::lock_guard<std::mutex> lock(clients_mutex);
  return all_connections;
}

void broadcast(const std::string &message,
               const std::shared_ptr<Client> &excluded = nullptr)
{
  for (const auto &client : client_snapshot())
    if (client != excluded && client->active.load())
      send_line(client, message);
}

std::string make_player_list_packet(
    const std::vector<std::shared_ptr<Client>> &snapshot,
    const std::shared_ptr<Client> &requester)
{
  std::string packet = "PLAYERS_BEGIN\n";
  for (const auto &client : snapshot)
    if (client->active.load() && client != requester)
      packet += "PLAYER\t" + std::to_string(client->id) + "\t"
          + client->name + "\n";
  packet += "PLAYERS_END\n";
  return packet;
}

void send_player_list_locked(const std::shared_ptr<Client> &requester)
{
  // clients_mutex is held by the caller during initial registration.
  // 首次加入时由调用者持有 clients_mutex，确保欢迎包和名单先于 JOIN。
  std::lock_guard<std::mutex> send_lock(requester->send_mutex);
  send_bytes_locked(requester, make_player_list_packet(clients, requester));
}

void send_player_list(const std::shared_ptr<Client> &requester)
{
  // Lock the recipient first, then snapshot membership and send the entire
  // roster as one batch. Slow readers cannot hold the global player lock.
  // 先锁定接收方，再复制名单并一次发送；慢客户端不会长期占用全局玩家锁。
  std::lock_guard<std::mutex> send_lock(requester->send_mutex);
  std::vector<std::shared_ptr<Client>> snapshot;
  {
    std::lock_guard<std::mutex> clients_lock(clients_mutex);
    snapshot = clients;
  }
  send_bytes_locked(requester, make_player_list_packet(snapshot, requester));
}

void remove_client(const std::shared_ptr<Client> &client)
{
  if (!client)
    return;

  client->active.store(false);
  bool removed_player = false;
  {
    std::lock_guard<std::mutex> lock(clients_mutex);
    const auto old_size = clients.size();
    clients.erase(std::remove(clients.begin(), clients.end(), client), clients.end());
    removed_player = clients.size() != old_size;
    all_connections.erase(
        std::remove(all_connections.begin(), all_connections.end(), client),
        all_connections.end());
  }

  close_client_socket(client);
  if (removed_player)
    {
      log("[leave] " + client->name + " (#" + std::to_string(client->id) + ")");
      broadcast("LEAVE\t" + std::to_string(client->id));
    }
}

void handle_client(const std::shared_ptr<Client> &client)
{
  const Socket socket = client->socket;
  set_receive_timeout(socket, 15000);
  set_send_timeout(socket, 3000);
  std::string pending;
  std::string line;

  // The first line must be HELLO<TAB>version<TAB>nickname.
  // 第一条消息必须是 HELLO<TAB>版本<TAB>昵称。
  if (!read_line(socket, pending, line))
    {
      remove_client(client);
      return;
    }

  // The handshake timeout is no longer needed after a valid HELLO.
  // 收到合法 HELLO 后取消握手超时，允许玩家正常长时间游玩。
  set_receive_timeout(socket, 0);

  const auto hello = split_tabs(line);
  if (hello.size() != 3 || hello[0] != "HELLO"
      || hello[1] != std::to_string(protocol_version))
    {
      send_line(client, "ERROR\tprotocol_mismatch");
      remove_client(client);
      return;
    }

  client->name = clean_field(trim(hello[2]), maximum_nickname_size);
  if (client->name.empty())
    client->name = "Driver";

  bool server_full = false;
  {
    std::lock_guard<std::mutex> lock(clients_mutex);
    if (static_cast<int>(clients.size()) >= server_config.maximum_players)
      server_full = true;
    else
      {
        client->id = next_player_id.fetch_add(1);
        clients.push_back(client);

        // Welcome and initial roster are sent while membership is locked.
        // 加入成员表时锁住成员列表，确保新客户端先收到握手和初始名单。
        if (!send_line(client, "WELCOME\t" + std::to_string(protocol_version) + "\t"
                               + std::to_string(client->id) + "\t" + server_config.name))
          {
            clients.pop_back();
            server_full = true;
          }
        else
          send_player_list_locked(client);
      }
  }

  if (server_full)
    {
      if (client->active.load())
        send_line(client, "ERROR\tserver_full");
      remove_client(client);
      return;
    }

  log("[join] " + client->name + " (#" + std::to_string(client->id) + ")");
  broadcast("JOIN\t" + std::to_string(client->id) + "\t" + client->name, client);

  while (client->active.load() && read_line(socket, pending, line))
    {
      if (line.empty())
        continue;

      if (line == "LIST")
        send_player_list(client);
      else if (line.rfind("CHAT\t", 0) == 0)
        {
          const std::string message = clean_field(line.substr(5), maximum_chat_size);
          if (!message.empty())
            broadcast("CHAT\t" + std::to_string(client->id) + "\t"
                      + client->name + "\t" + message);
        }
      else if (line.rfind("PING\t", 0) == 0)
        send_line(client, "PONG\t" + clean_field(line.substr(5), 64));
      else if (line.rfind("POS\t", 0) == 0)
        {
          // Position data is relayed only; the game client remains authoritative.
          // 服务端只转发位置数据；游戏状态由客户端游戏集成层提供。
          const auto fields = split_tabs(line);
          if (valid_position_message(fields))
            broadcast("STATE\t" + std::to_string(client->id) + "\t"
                      + fields[1] + "\t" + fields[2] + "\t" + fields[3]
                      + "\t" + fields[4] + "\t" + fields[5], client);
          else
            send_line(client, "ERROR\tinvalid_position");
        }
      else if (line == "BYE")
        break;
      else
        send_line(client, "ERROR\tunknown_command");
    }

  remove_client(client);
}

void print_help(const char *program)
{
  std::cout
    << "Open Euro Truck Multiplayer Server\n"
    << "Usage: " << program << " [options]\n\n"
    << "Options:\n"
    << "  --host ADDRESS   IPv4 bind address (default: 0.0.0.0)\n"
    << "  --port PORT      TCP port (default: 27015)\n"
    << "  --name NAME      Server name\n"
    << "  --config PATH    Configuration file path\n"
    << "  --help           Show this help\n";
}

std::filesystem::path executable_path(const char *argument_zero)
{
#ifdef _WIN32
  std::wstring path(32768, L'\0');
  const DWORD length = GetModuleFileNameW(nullptr, path.data(),
                                           static_cast<DWORD>(path.size()));
  if (length > 0 && length < path.size())
    {
      path.resize(length);
      return std::filesystem::path(path);
    }
#else
  char path[PATH_MAX + 1];
  const ssize_t length = ::readlink("/proc/self/exe", path, PATH_MAX);
  if (length > 0)
    {
      path[length] = '\0';
      return std::filesystem::path(path);
    }
#endif

  // Fallback for systems without a native executable-path API.
  // 不支持原生程序路径接口时，退回 argv[0] 的绝对路径。
  try
    {
      return std::filesystem::absolute(argument_zero);
    }
  catch (...)
    {
      return std::filesystem::current_path() / argument_zero;
    }
}

} // namespace

int main(int argc, char **argv)
{
  const auto application_dir = executable_path(argv[0]).parent_path();
  auto config_path = application_dir / "config" / "server.ini";

  for (int index = 1; index < argc; ++index)
    if (std::string(argv[index]) == "--help")
      {
        print_help(argv[0]);
        return 0;
      }
    else if (std::string(argv[index]) == "--config" && index + 1 < argc)
      config_path = argv[++index];

  if (!std::filesystem::exists(config_path))
    {
      if (!write_default_config(config_path))
        {
          std::cerr << "[error] Cannot create config file: " << config_path << std::endl;
          return 1;
        }
    }
  load_config(config_path, server_config);

  for (int index = 1; index < argc; ++index)
    {
      const std::string argument = argv[index];
      if (argument == "--host" && index + 1 < argc)
        server_config.host = argv[++index];
      else if (argument == "--name" && index + 1 < argc)
        server_config.name = clean_field(argv[++index], 64);
      else if (argument == "--port" && index + 1 < argc)
        {
          try
            {
              const int value = std::stoi(argv[++index]);
              if (value >= 1 && value <= 65535)
                server_config.port = static_cast<unsigned short>(value);
            }
          catch (...) {}
        }
    }

  if (server_config.name.empty())
    server_config.name = "Open Euro Truck Multiplayer";

  try
    {
      std::filesystem::create_directories(application_dir / "data");
    }
  catch (const std::exception &error)
    {
      std::cerr << "[error] Cannot create portable data directory: "
                << error.what() << std::endl;
      return 1;
    }
  log_file.open(application_dir / "data" / "server.log", std::ios::app);

#ifdef _WIN32
  WSADATA winsock_data{};
  if (WSAStartup(MAKEWORD(2, 2), &winsock_data) != 0)
    {
      log("[error] WSAStartup failed");
      return 1;
    }
#endif

  const Socket listener = ::socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
  if (listener == invalid_socket)
    {
      log("[error] Could not create listening socket");
#ifdef _WIN32
      WSACleanup();
#endif
      return 1;
    }

  int reuse_address = 1;
  setsockopt(listener, SOL_SOCKET, SO_REUSEADDR,
#ifdef _WIN32
             reinterpret_cast<const char *>(&reuse_address),
#else
             &reuse_address,
#endif
             sizeof(reuse_address));

  sockaddr_in address{};
  address.sin_family = AF_INET;
  address.sin_port = htons(server_config.port);
  if (inet_pton(AF_INET, server_config.host.c_str(), &address.sin_addr) != 1)
    {
      log("[error] Invalid IPv4 bind address: " + server_config.host);
      close_socket(listener);
#ifdef _WIN32
      WSACleanup();
#endif
      return 1;
    }

  if (::bind(listener, reinterpret_cast<sockaddr *>(&address), sizeof(address)) != 0
      || ::listen(listener, 64) != 0)
    {
      log("[error] Could not bind/listen. Check the address, port, and permissions.");
      close_socket(listener);
#ifdef _WIN32
      WSACleanup();
#endif
      return 1;
    }

  std::signal(SIGINT, handle_signal);
  std::signal(SIGTERM, handle_signal);

  log("[ready] " + server_config.name);
  log("[ready] Listening on " + server_config.host + ":" + std::to_string(server_config.port));
  log("[ready] Press Ctrl+C to stop.");

  while (server_running.load())
    {
      fd_set read_set;
      FD_ZERO(&read_set);
      FD_SET(listener, &read_set);
      timeval timeout{};
      timeout.tv_sec = 1;
      timeout.tv_usec = 0;

#ifdef _WIN32
      const int ready = ::select(0, &read_set, nullptr, nullptr, &timeout);
#else
      const int ready = ::select(listener + 1, &read_set, nullptr, nullptr, &timeout);
#endif
      if (ready <= 0)
        continue;

      sockaddr_in peer{};
#ifdef _WIN32
      int peer_size = sizeof(peer);
#else
      socklen_t peer_size = sizeof(peer);
#endif
      const Socket connection = ::accept(listener,
                                          reinterpret_cast<sockaddr *>(&peer),
                                          &peer_size);
      if (connection == invalid_socket)
        continue;

      const unsigned int worker_limit =
          static_cast<unsigned int>(server_config.maximum_players + 8);
      if (active_workers.load() >= worker_limit)
        {
          close_socket(connection);
          continue;
        }

      std::shared_ptr<Client> client;
      bool worker_reserved = false;
      try
        {
          client = std::make_shared<Client>();
          client->socket = connection;
          {
            std::lock_guard<std::mutex> lock(clients_mutex);
            all_connections.push_back(client);
          }

          active_workers.fetch_add(1);
          worker_reserved = true;
          std::thread([client]() {
            try
              {
                handle_client(client);
              }
            catch (const std::exception &error)
              {
                log(std::string("[error] Client worker exception: ") + error.what());
                remove_client(client);
              }
            catch (...)
              {
                log("[error] Unknown client worker exception");
                remove_client(client);
              }

            {
              std::lock_guard<std::mutex> lock(worker_mutex);
              if (active_workers.fetch_sub(1) == 1)
                worker_condition.notify_all();
            }
          }).detach();
        }
      catch (...)
        {
          if (client)
            remove_client(client);
          else
            close_socket(connection);
          if (worker_reserved)
            {
              std::lock_guard<std::mutex> lock(worker_mutex);
              if (active_workers.fetch_sub(1) == 1)
                worker_condition.notify_all();
            }
          log("[error] Could not start a client worker thread");
        }
    }

  // Stop authenticated and pre-authentication sockets, then wait for workers.
  // 关闭已登录与尚未完成握手的连接，并等待工作线程退出。
  for (const auto &client : all_connection_snapshot())
    close_client_socket(client);

  {
    std::unique_lock<std::mutex> lock(worker_mutex);
    worker_condition.wait(lock, [] {
      return active_workers.load() == 0;
    });
  }

  close_socket(listener);
#ifdef _WIN32
  WSACleanup();
#endif
  log("[stopped] Server stopped.");
  return 0;
}
