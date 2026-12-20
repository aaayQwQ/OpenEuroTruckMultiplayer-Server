# GNU Make build file for Open Euro Truck Multiplayer Server.
# GNU Make 构建文件；本项目不使用 CMake。

CXX ?= c++
EXEEXT :=
ifeq ($(OS),Windows_NT)
  EXEEXT := .exe
endif
CPPFLAGS ?= -Isrc
CXXFLAGS ?= -O2 -std=c++17 -Wall -Wextra -Wpedantic
LDFLAGS ?=
LDLIBS ?=

ifeq ($(OS),Windows_NT)
  # Include the MinGW C/C++ runtime statically for a portable server binary.
  # Windows 便携版静态链接 MinGW 运行库，减少额外 DLL 依赖。
  LDFLAGS += -static -static-libgcc -static-libstdc++
  LDLIBS += -lws2_32
endif

PROGRAM := oetm-server$(EXEEXT)
BUILD_DIR := build
TARGET := $(BUILD_DIR)/$(PROGRAM)
SOURCES := src/main.cpp
OBJECTS := $(SOURCES:src/%.cpp=$(BUILD_DIR)/%.o)
DEPENDS := $(OBJECTS:.o=.d)

PACKAGE_DIR := dist/OpenEuroTruckMultiplayer-Server
PREFIX ?= /usr/local
DESTDIR ?=

.PHONY: all clean distclean check install uninstall package

all: $(TARGET)

$(TARGET): $(OBJECTS)
	$(CXX) $(LDFLAGS) -o $@ $(OBJECTS) $(LDLIBS)

$(BUILD_DIR)/%.o: src/%.cpp
	mkdir -p $(BUILD_DIR)
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) -MMD -MP -c $< -o $@

check: $(TARGET)
	$(TARGET) --help
ifeq ($(OS),Windows_NT)
	@echo "Protocol integration tests run on POSIX CI; Windows compile and smoke test completed."
else
	python3 tests/integration.py $(TARGET)
endif

# Create a self-contained server directory with local config/data folders.
# 创建包含本地配置与数据目录的便携式服务端文件夹。
package: $(TARGET)
	rm -rf "$(PACKAGE_DIR)"
	mkdir -p "$(PACKAGE_DIR)/config" "$(PACKAGE_DIR)/data"
	cp $(TARGET) "$(PACKAGE_DIR)/"
	cp config/server.ini.example "$(PACKAGE_DIR)/config/server.ini"

install: $(TARGET)
	install -d "$(DESTDIR)$(PREFIX)/bin"
	install -m 755 $(TARGET) "$(DESTDIR)$(PREFIX)/bin/$(PROGRAM)"

uninstall:
	rm -f "$(DESTDIR)$(PREFIX)/bin/$(PROGRAM)"

clean:
	rm -rf $(BUILD_DIR)

distclean: clean

-include $(DEPENDS)
